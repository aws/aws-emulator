// SPDX-License-Identifier: CC0-1.0

//! Serving an operation AUDITED: one wrapper that records each call a service serves
//! through it as a management event, so CloudTrail's `LookupEvents` reports it.
//!
//! # Why a wrapper and not per-handler code
//!
//! Every control-plane API call of an account is a management event, which makes the
//! recording a property of SERVING a call rather than of any one operation: an operation
//! that records its own call records the same six facts as its neighbour, and an operation
//! nobody remembered to edit records nothing at all. So the recording lives here, once,
//! and a service serves its modelled operations through it
//! ([`AuditedTable`], handed back from `Service::override_operation`).
//!
//! The wrapper sits at the TYPED seam ([`Operation`]), not at the wire: it is handed the
//! deserialized input before the handler runs and the handler's own `Result` after, which
//! is what lets one rule hold for every operation —
//!
//! * `eventName` is the name the serving service publishes the operation's calls under
//!   ([`AuditedService::event_name`]), which is the operation's modelled name
//!   ([`Operation::NAME`]) unless that service spells it otherwise;
//! * `requestParameters` / `responseElements` are the built input and output rendered
//!   against their own schemas ([`crate::management_events::recorded_shape`]), so a
//!   member whose value the serving API withholds is redacted or left out rather than
//!   stored — and a call STOPPED BEFORE IT WAS DISPATCHED records neither, because the
//!   parameters report what a call that was admitted and dispatched carried
//!   ([`crate::management_events::recorded_request_parameters`]);
//! * `additionalEventData` is what the serving service reported about the call beside its
//!   parameters, from inside the typed call ([`report_additional_event_data`]) — nothing
//!   for a service that reports none, which is most of them;
//! * `errorCode` / `errorMessage` come from the error channel the caller was answered
//!   through ([`crate::management_events::recorded_failure`]), classified by the serving
//!   control plane ([`AuditedService::recorded_refusal`]), so a failed call records the
//!   fault SHAPE's name wherever that control plane hands CloudTrail the exception it
//!   answered — which is almost everywhere;
//! * `userIdentity` is the credential the request was signed with, and — for a call made
//!   with a session the account's session directory holds — the session's own principal,
//!   the role that issued it and the source identity it carries
//!   ([`AuditedService::recorded_session`]);
//! * `requestID` is the id the CALLER was answered under
//!   ([`crate::query_error_envelope::named_request`]), so a client holding a response can
//!   find the record of that very call rather than guessing which of two records of one
//!   operation is its own. That id exists only once the response has been rendered, which
//!   is why the record built in the handler is HELD until the run that renders it finishes.
//!
//! Nothing else about the request changes: the wrapper runs the framework's own
//! deserialize -> validate -> handle -> serialize sequence for the operation it wraps
//! ([`smithy_server_runtime::run_operation_http`]), forwards the operation's modelled auth
//! schemes, and leaves every status, code and message to the framework.
//!
//! # The second reader of the same record
//!
//! A management event has two readers, so the wrapper has two sinks for one record: the
//! log CloudTrail's `LookupEvents` reads, and — while a trail of the Region is logging
//! calls of this kind — the account's default EventBridge bus, which CloudTrail publishes
//! each logged call onto as `AWS API Call via CloudTrail`
//! ([`crate::api_call_events`]). The record is written once and the event published from
//! that same record, so a rule matching the fan-out sees exactly what a lookup reports.
//! A call of [`CallKind::Reporting`] is published on that channel too, carrying `readOnly`
//! true: which rules a read-only management event reaches is decided by each rule's state
//! in EventBridge, not here.
//!
//! # The calls of a service's DATA plane
//!
//! CloudTrail classes an account's API calls in two, and the two are delivered to different
//! readers: a management event is the control-plane call this wrapper records above, while a
//! call on the CONTENTS of one resource is a DATA event — never event history, never the
//! `AWS API Call via CloudTrail` channel, and delivered to a trail's bucket only while one
//! of that trail's event selectors admits it ([`crate::data_events`]). Which class a call
//! falls in is CloudTrail's own and is stated per operation where the table is built
//! ([`AuditedTable::serves_data_event`]), beside that operation's read/write kind: the
//! record itself is built from the typed call by the same code either way, so the two
//! classes cannot report one call's parameters, identity or outcome differently.
//!
//! # What is NOT recorded
//!
//! A call the scaffold refused as not implemented ([`NOT_IMPLEMENTED_SHAPE_NAME`]) was
//! never served, so no event is recorded for it: event history is the record of the calls
//! an account's APIs actually served, and an emulator gap is not one of them.
//!
//! Neither is a request the FRAMEWORK refused before any handler ran — a body that does
//! not deserialize, a member outside a modelled constraint, a pre-dispatch
//! authentication refusal. Those are answered without the typed call this wrapper hangs
//! off ever happening, so the input and the error channel a record is built from do not
//! exist; a reader should expect event history here to hold the calls that REACHED an
//! operation. Recording them too needs a seam that can name the operation and render its
//! fault from the framework's own pre-dispatch failure, which this wrapper is not.
//!
//! Recording is BEST EFFORT, as every other recorder in this tree: a service whose log is
//! unreachable (a unit test over a bare engine) still serves the call, because failing a
//! caller because the audit log is unreachable would be a worse answer than serving it
//! unrecorded.

use std::cell::RefCell;
use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext,
    OperationError, OperationRoutingTable, PreDispatchProtocol, ServerHttpProtocol, Service,
    ServiceIdentity,
};

use crate::management_events::{
    recorded_caller, recorded_failure_of, recorded_request_parameters, recorded_shape_as,
    recorded_user_agent, RecordedDocumentForm, RecordedSession, ServedApiCall, WithheldFromRecord,
};
use crate::query_error_envelope::named_request;

thread_local! {
    /// The record of the call this thread is serving, built as the last thing the handler's
    /// own run does and taken by [`RecordedCall`] once the response that answers it exists —
    /// which is the only moment the id the caller was answered under is known.
    ///
    /// # The invariant this rests on
    ///
    /// The two sides of it are ONE poll apart, which is what makes a thread-local the right
    /// home: the framework's sequence serializes the handler's result and returns with
    /// nothing awaited after `Operation::handle`
    /// ([`smithy_server_runtime::run_operation_http`]), and the layer that takes the record
    /// is the one that awaited that sequence — so nothing else can run on this thread
    /// between the record being put here and `taken_record` taking it. An operation served
    /// behind one more wrapper ([`AuditedTable::serve_behind`]) is part of that invariant:
    /// such a wrapper must not await anything AFTER the framework sequence it drives, or the
    /// task may resume on another thread and leave the record behind.
    ///
    /// Nothing is left to be quietly wrong if that ever stops holding. The record is TAKEN
    /// rather than read, the run about to serve a call clears the slot first
    /// ([`forget_any_unanswered`]), and a record found where the slot should be empty is
    /// DISCARDED rather than written: a record may never name a request no caller was
    /// answered under, and may never be attributed to another call. Empty means nothing was
    /// recorded for the call — an operation the scaffold refused, or a request the framework
    /// answered before any handler ran.
    static PENDING_RECORD: RefCell<Option<ServedApiCall>> = const { RefCell::new(None) };

    /// What the service serving this call reports about it beside its parameters — the
    /// record's `additionalEventData` ([`report_additional_event_data`]).
    ///
    /// A slot of its own rather than a field written on the record, because the two are
    /// known at different moments: this is reported from INSIDE the typed call, where the
    /// request the service reads it off still exists, and the record is built when that
    /// call returns. The same one-poll invariant [`PENDING_RECORD`] rests on holds for it,
    /// and the same fail-safe: it is TAKEN with the record it belongs to, and the run about
    /// to serve a call clears it first, so what one call reported can never be written onto
    /// another's record.
    static PENDING_ADDITIONAL_DATA: RefCell<Option<serde_json::Value>> =
        const { RefCell::new(None) };
}

/// What the serving service reported about the call this thread is serving, taken out of
/// the slot so it is read once.
fn taken_additional_data() -> Option<serde_json::Value> {
    PENDING_ADDITIONAL_DATA.with(|slot| slot.borrow_mut().take())
}

/// Report the facts the SERVING service carries in the record of the call this thread is
/// serving, beside the parameters that call was dispatched with — the event's
/// `additionalEventData`.
///
/// What it is for: a service whose records name the resource a call addressed by an
/// identifier the request itself did not carry — because the identifier the request DID
/// carry is a value its records withhold. Reported from inside the typed call, where that
/// request can still be read, and written onto the record the audited wrapper builds when
/// the call returns.
///
/// Called with nothing awaited between it and the handler's own return, for the reason
/// `PENDING_ADDITIONAL_DATA` states.
pub fn report_additional_event_data(data: serde_json::Value) {
    PENDING_ADDITIONAL_DATA.with(|slot| *slot.borrow_mut() = Some(data));
}

/// The record this thread is holding, taken out of the slot so it is read once.
fn taken_record() -> Option<ServedApiCall> {
    PENDING_RECORD.with(|slot| slot.borrow_mut().take())
}

/// Drop whatever record this thread may still hold.
///
/// There is one only if the invariant in [`PENDING_RECORD`] stopped holding, which no
/// composition in this tree does. It is DISCARDED rather than written, and that is the whole
/// of the choice: the id the caller of that call was answered under is no longer reachable,
/// and a record naming an id no response carried is the very defect a record's `requestID`
/// exists to prevent — so the alternatives are a record that lies and no record, and no
/// record is the honest one.
fn forget_any_unanswered() {
    drop(taken_record());
    drop(taken_additional_data());
}

/// Hold `call` until the response that answers it exists.
///
/// The slot is empty by then — the run serving this call cleared it — so a record found in
/// it is dropped by [`forget_any_unanswered`] rather than overwritten where it sits.
fn hold_record(call: ServedApiCall) {
    forget_any_unanswered();
    PENDING_RECORD.with(|slot| *slot.borrow_mut() = Some(call));
}

/// Hold the record of a call a HANDLER built itself, until the response that answers it
/// exists.
///
/// The same slot [`AuditedOperation`] holds its own records in, for the service whose
/// handlers build the record rather than letting the wrapper render it from the typed call —
/// a record naming the resource the call addressed, say. Everything after the hold is the
/// same for both: [`RecordedCall`] takes the record once the response exists, writes it with
/// the id the CALLER was answered under, and delivers what the account's CloudTrail delivers
/// for it. So a service that builds its own records still has them recorded, published onto
/// the default event bus and written into each logging trail's bucket, exactly as a service
/// served through an [`AuditedTable`] does.
///
/// Called as the LAST thing such a handler does, for the reason `PENDING_RECORD` states: the
/// record is handed to the layer that awaited the handler's own run, so nothing may be
/// awaited in between.
pub fn hold_management_event(call: ServedApiCall) {
    hold_record(call);
}

/// Hold the record of a call a service REFUSED BEFORE it reached an operation at all, until
/// the response that answers it exists.
///
/// The wrapper above builds its record from the TYPED call, so a request answered before any
/// handler ran — a member outside a modelled constraint, a permission check decided ahead of
/// dispatch — has no input and no error channel for it to read. Such a call is still one an
/// account's API answered, and event history holds the calls it answered whatever each one
/// answered, so the layer that DID word that refusal records it here: it knows the operation
/// the request named, the kind of call it was and the code and message the caller was
/// answered with, which is everything the record carries beyond what the serving service
/// already answers for ([`AuditedService`]).
///
/// The record carries NO `requestParameters`: those report what a call that was authorized
/// and DISPATCHED carried, and this one was neither
/// ([`crate::management_events::recorded_request_parameters`]). A layer that refused a call
/// it HAD read the request of reports those parameters through [`hold_refused`] instead.
/// `kind` is the OPERATION's own read/write property and not the outcome's, exactly as a
/// served call's is: a refused read is recorded as a read.
///
/// Called as the LAST thing before the refusal is answered, with nothing awaited in between,
/// for the reason `PENDING_RECORD` states.
pub fn hold_refused_before_dispatch(
    recorder: &dyn AuditedService,
    ctx: &OperationContext<'_>,
    operation: &'static str,
    kind: CallKind,
    error_code: &str,
    error_message: &str,
) {
    hold_refused(
        recorder,
        ctx,
        RefusedCall {
            operation,
            kind,
            error_code,
            error_message,
            // A call stopped at the permission check was never dispatched, so there is
            // nothing it was dispatched with to record.
            request_parameters: recorded_request_parameters(serde_json::Value::Null, true),
            response_elements: None,
        },
    );
}

/// What a service knows about a call it REFUSED before the operation ran, for the layer that
/// worded that refusal to record ([`hold_refused`]).
pub struct RefusedCall<'a> {
    /// The modelled name of the operation the request named.
    pub operation: &'static str,
    /// The OPERATION's own read/write property, not the outcome's.
    pub kind: CallKind,
    /// The fault shape's name the caller was answered with — the record's `errorCode`.
    pub error_code: &'a str,
    /// The text that went with it — the record's `errorMessage`.
    pub error_message: &'a str,
    /// The members the refused request carried, as the record's `requestParameters`: JSON
    /// null for a call that was never dispatched (see
    /// [`crate::management_events::recorded_request_parameters`]), and the document the
    /// request held for a refusal decided FROM that request — a member outside a modelled
    /// constraint is refused from the very request a record then reports.
    pub request_parameters: serde_json::Value,
    /// What the refusal ANSWERED, for a service whose records carry the document its clients
    /// read a failure out of; `None` for the services whose refusals answer no document a
    /// record reports.
    pub response_elements: Option<serde_json::Value>,
}

/// Hold the record of a call `recorder`'s own layer refused before it reached its operation,
/// until the response that answers it exists.
///
/// Everything the SERVICE answers for is read off `recorder` exactly as a served call's is
/// ([`AuditedService`]), so a refused call and a served one cannot report one caller, one
/// Region or one account two ways; what the refusing layer contributes is [`RefusedCall`].
///
/// Called as the LAST thing before the refusal is answered, with nothing awaited in between,
/// for the reason `PENDING_RECORD` states.
///
/// `recorder` is taken as the TRAIT rather than as a type parameter: this body reads nothing
/// but the trait's own methods, and a body per recording service of the workspace is paid for
/// in full by the one integration-test binary that links every service crate at once,
/// unoptimised. A caller still passes `&<its own service>`, which coerces here.
pub fn hold_refused(
    recorder: &dyn AuditedService,
    ctx: &OperationContext<'_>,
    refused: RefusedCall<'_>,
) {
    // How the SERVING control plane classifies that refusal for CloudTrail, which is the
    // same question for a refusal decided ahead of the handler as for one the handler
    // answered ([`AuditedService::recorded_refusal`]).
    let (error_code, error_message) = recorder.recorded_refusal(AuditedRefusal {
        operation: refused.operation,
        error_code: refused.error_code,
        error_message: refused.error_message,
    });
    let caller = recorded_caller(ctx.parts());
    // WHO made the refused call, and as whose identity — the same statement a SERVED call's
    // record carries ([`crate::invoking_service`]): the service that refused it answers for
    // the record either way.
    let invoking = crate::invoking_service::invoking_service(ctx.parts());
    let session = invoking
        .as_ref()
        .and_then(|invoking| invoking.acting_as.clone())
        .or_else(|| {
            caller
                .access_key_id
                .as_deref()
                .and_then(|access_key_id| recorder.recorded_session(access_key_id))
        });
    hold_record(ServedApiCall {
        event_name: recorder.event_name(refused.operation),
        event_source: recorder.event_source().to_string(),
        aws_region: recorder.region(ctx),
        read_only: refused.kind.read_only(),
        access_key_id: caller.access_key_id,
        user_name: session
            .as_ref()
            .map_or(caller.user_name, |session| session.user_name.clone()),
        principal_type: session.as_ref().map_or_else(
            || caller.principal_type.to_string(),
            |session| session.principal_type.clone(),
        ),
        // The unique id of the IAM entity a LONG-TERM credential speaks for is IAM's to mint,
        // and a serving service resolves none, so such a record leaves it out rather than
        // naming a principal nothing resolved. A session's own principal id is the session's,
        // and the directory holds it.
        principal_id: session.as_ref().map(|session| session.principal_id.clone()),
        // A call signed with an AWS credential was authenticated by this account, not by an
        // external provider.
        identity_provider: None,
        // WHOSE call this was: the caller's own, unless another service of this emulator made
        // it while carrying out a call of that caller's
        // ([`crate::invoking_service`]) — a refusal is recorded by the service that
        // answered it, so the service that MADE the call names itself on this record too.
        invoked_by: invoking.map(|invoking| invoking.principal),
        session,
        account_id: recorder.account_id(),
        user_agent: recorded_user_agent(ctx.parts()),
        // The transport the refused call arrived over, read off the very request that was
        // refused: a record of a refusal states it exactly as a served call's record does.
        transport: crate::recorded_transport::recorded_transport(ctx.parts()),
        // A refused request addressed whatever it addressed and nothing resolved any of it:
        // the resources an event names are the ones the call acted on.
        resources: Vec::new(),
        request_parameters: refused.request_parameters,
        response_elements: refused.response_elements,
        additional_event_data: None,
        error_code: Some(error_code),
        error_message: Some(error_message),
    });
}

/// The wire error code of the scaffold's "not implemented" signal, which every generated
/// service's error channel renders a stub with (`crate::scaffolded` in each service
/// crate). A call it refused reached no implementation, so it is not an event.
pub const NOT_IMPLEMENTED_SHAPE_NAME: &str = "NotImplemented";

/// The HTTP status that signal renders: a 501, deliberately not a retryable 5xx. Both it
/// and the name above must match before a failure is read as the scaffold's, so a modelled
/// error a service's own model happens to name `NotImplemented` — answered with that
/// model's own status by a handler that DID serve the call — is still recorded.
pub const NOT_IMPLEMENTED_STATUS: u16 = 501;

/// The fault shape's OTHER members, as a record reports them: everything a client reads
/// about a refusal beside its text, which the record carries as its `errorMessage` instead.
///
/// Rendered against the shape's own schema and withheld exactly as the parameters are, so a
/// `@sensitive` member of a fault shape is no more readable in a record than one of a
/// request. What a service then DOES with it is its own ([`AuditedService::recorded_answer`]):
/// most carry no document for a refusal at all.
pub fn recorded_detail<E: OperationError>(
    error: &E,
    withheld: WithheldFromRecord<'_>,
) -> serde_json::Map<String, serde_json::Value> {
    recorded_detail_of(error.as_serializable(), error.variant_schema(), withheld)
}

/// [`recorded_detail`] for a refusal held as its SHAPE rather than as an operation's error
/// channel: what a service's own layer has when it refuses a call before any handler ran
/// ([`hold_refused`]).
///
/// One rendering for both, so a refusal decided ahead of the handler and one decided inside
/// it cannot drift in how a record reports its detail.
pub fn recorded_detail_of(
    refusal: &dyn ::aws_smithy_schema::serde::SerializableStruct,
    schema: &::aws_smithy_schema::Schema,
    withheld: WithheldFromRecord<'_>,
) -> serde_json::Map<String, serde_json::Value> {
    recorded_detail_in(
        refusal,
        schema,
        withheld,
        RecordedDocumentForm::ModelledMembers,
    )
}

/// [`recorded_detail_of`] in the document `form` the serving API's own records use
/// ([`AuditedService::recorded_document_form`]), so a refusal's detail names its members the
/// way that service's parameters and answers name theirs.
pub fn recorded_detail_in(
    refusal: &dyn ::aws_smithy_schema::serde::SerializableStruct,
    schema: &::aws_smithy_schema::Schema,
    withheld: WithheldFromRecord<'_>,
    form: RecordedDocumentForm,
) -> serde_json::Map<String, serde_json::Value> {
    recorded_detail_as(
        refusal,
        schema,
        withheld,
        form,
        ::std::default::Default::default(),
    )
}

/// [`recorded_detail_in`], carrying each blob member as `blobs` says this API's records
/// carry one ([`crate::management_events::RecordedBlobForm`]).
pub fn recorded_detail_as(
    refusal: &dyn ::aws_smithy_schema::serde::SerializableStruct,
    schema: &::aws_smithy_schema::Schema,
    withheld: WithheldFromRecord<'_>,
    form: RecordedDocumentForm,
    blobs: crate::management_events::RecordedBlobForm,
) -> serde_json::Map<String, serde_json::Value> {
    /// The member of a rendered fault shape that IS its text.
    const RENDERED_MESSAGE_MEMBER: &str = "message";

    crate::management_events::recorded_shape_as(refusal, schema, withheld, form, blobs)
        .as_object()
        .map(|members| {
            members
                .iter()
                .filter(|(name, _)| !name.eq_ignore_ascii_case(RENDERED_MESSAGE_MEMBER))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// What the serving SERVICE contributes to each record: the facts that are the same for
/// every call it serves, plus the per-call ones it alone can resolve.
///
/// Implemented once per service (on a value holding that service's engine handle), so the
/// wrapper names no engine type and no service state.
pub trait AuditedService: Send + Sync + 'static {
    /// Record one served call in the account's management-event log, or drop it when this
    /// engine carries no log.
    ///
    /// `answered_as` is the request id the CALLER was answered under, which the record
    /// carries as its `requestID`.
    ///
    /// Answers what the account's CloudTrail DELIVERS for the call, when a trail of the
    /// Region is logging one of its kind — which [`RecordedCall`] publishes onto the default
    /// event bus and writes into each logging trail's bucket. `None` is a call nothing is
    /// delivered for: no trail logs it, or this engine carries no log at all.
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<crate::api_call_events::DeliveredApiCall>;

    /// The `eventSource` every record of this service carries: its endpoint prefix in
    /// CloudTrail's `<prefix>.amazonaws.com` form.
    fn event_source(&self) -> &'static str;

    /// The `eventName` CloudTrail PUBLISHES the calls of `operation` under, which for
    /// almost every service is the operation's own modelled name — the default.
    ///
    /// It is a seam because a few services publish a name of their own: a REST API whose
    /// operations are versioned per URI reports the operation name with that version's
    /// marker appended, so a client filtering a lookup by `EventName` has to be told the
    /// name the service publishes rather than the shape name. Only the NAME changes; which
    /// resources and which additional data a record carries are still asked for under the
    /// modelled name, so a service states its own spelling once, here.
    fn event_name(&self, operation: &'static str) -> String {
        operation.to_string()
    }

    /// The `eventName` a DISPATCHED call of `operation` is published under, for a service
    /// whose name for a call depends on WHAT that call addressed as well as on the operation.
    ///
    /// The default is [`Self::event_name`], the spelling that depends on the operation alone,
    /// which is the whole of it for every service whose records name a call one way. A
    /// service overrides this one where the same operation is published under two names
    /// because it performs two different statements — which of them it ran is then read off
    /// `request_parameters`, the document the record carries
    /// ([`Self::recorded_parameters`]). A call that was STOPPED before dispatch was
    /// dispatched with nothing, so its record is named by [`Self::event_name`] alone
    /// ([`hold_refused`]).
    fn event_name_of(
        &self,
        operation: &'static str,
        request_parameters: &serde_json::Value,
    ) -> String {
        let _ = request_parameters;
        self.event_name(operation)
    }

    /// The Region the call was served in, read off the request the way this service reads
    /// it everywhere else.
    fn region(&self, ctx: &OperationContext<'_>) -> String;

    /// The Region the call was served in, for a service that reads it off the RESOURCE the
    /// call addressed as well as off the request.
    ///
    /// The default is [`Self::region`], the reading every service takes off the request
    /// itself. A service overrides it when the request ALONE cannot name the Region: an
    /// operation the model serves without a signature carries no credential scope, and this
    /// emulator serves every Region on one endpoint, so for such a call the Region of the
    /// regional resource the parameters name is the Region the call was served in — the one
    /// the client reached the service's endpoint in, since a regional resource answers in
    /// its own Region only.
    ///
    /// `operation` is the modelled name of the operation that served the call and
    /// `request_parameters` the document the record carries, for the same reason
    /// [`Self::resources`] takes them.
    fn served_region(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        ctx: &OperationContext<'_>,
    ) -> String {
        let _ = (operation, request_parameters);
        self.region(ctx)
    }

    /// The account the call was served for.
    fn account_id(&self) -> String;

    /// The resources the call acted on, from the parameters it carried — the pairs
    /// CloudTrail reports in an event's `Resources`, which a lookup by `ResourceName` or
    /// `ResourceType` filters on. The default is none: a service that can name the
    /// resource a call addressed overrides this.
    ///
    /// `operation` is the modelled name of the operation that served the call, because
    /// which resource a parameter names can be the OPERATION's fact rather than the
    /// member's: one member name (`Name`) addresses a different kind of resource on each
    /// of the creates that carry it.
    ///
    /// Asked only for a call that was DISPATCHED: a call the serving API stopped before
    /// dispatch ([`Self::stopped_before_dispatch`]) reached no operation and so referenced no
    /// resource, and its record names none — the same condition that leaves its
    /// `requestParameters` null.
    fn resources(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        region: &str,
    ) -> Vec<crate::management_events::AuditedResource> {
        let _ = (operation, request_parameters, region);
        Vec::new()
    }

    /// The resources the call acted on, from the parameters it carried AND the answer it
    /// made — the reading for a call that MINTS the resource it acted on, whose identifier
    /// no request carries because the serving API hands it out.
    ///
    /// The default is [`Self::resources`], the reading off the parameters alone, which is
    /// the whole of it for every call that addresses a resource that already exists. A
    /// service overrides this one where a create's record must name what the create made:
    /// `response_elements` is the document the record reports for that call
    /// ([`Self::recorded_answer`]), already withheld member by member, and it is `None` for
    /// a reporting call and for one that was refused — so such a record names only what its
    /// request addressed.
    fn resources_answered(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        response_elements: Option<&serde_json::Value>,
        region: &str,
    ) -> Vec<crate::management_events::AuditedResource> {
        let _ = response_elements;
        self.resources(operation, request_parameters, region)
    }

    /// The members this service's model declares `@sensitive` whose records carry the
    /// redaction literal in place of the value. A value held at one of them is replaced by
    /// that literal and never stored.
    fn sensitive_members(&self) -> &'static [&'static str];

    /// The SESSION the credential a call was signed with belongs to, read off the
    /// account's shared session directory
    /// ([`crate::management_events::SessionAuditDirectory`]) — which is what makes a call
    /// made with temporary credentials recorded as the session it was made by, with the
    /// role that issued the session and the source identity the session carries.
    ///
    /// The default is `None`: the directory is a store in the shared engine, and a service
    /// reaches engine state through its own accessor, so a service that records calls
    /// answers this with that accessor (and one whose engine carries no directory records
    /// no session context, exactly as it records nothing when the log is unreachable).
    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        let _ = access_key_id;
        None
    }

    /// What this service reports about the call BESIDE its parameters — the record's
    /// `additionalEventData` — for the facts the REQUEST itself already determines.
    ///
    /// The default is none. A service whose records carry such a fact answers it here rather
    /// than per handler, because nothing about it needs the handler to have run: the resource
    /// an identifier addresses in its FULL form, say, which a record reports beside the
    /// parameters because those carry the identifier the caller wrote. A fact only the HANDLER
    /// knows is reported from inside the typed call instead
    /// ([`report_additional_event_data`]), and what a handler reported wins — it saw the call.
    ///
    /// `operation` is the modelled name of the operation that served the call and `region` the
    /// Region it was served in, for the same reason [`Self::resources`] takes them.
    fn additional_event_data(
        &self,
        operation: &str,
        request_parameters: &serde_json::Value,
        region: &str,
    ) -> Option<serde_json::Value> {
        let _ = (operation, request_parameters, region);
        None
    }

    /// Whether a failure answered with this error identity is one this service decides
    /// BEFORE the operation acts on the request — its PERMISSION CHECK, or its VALIDATION of
    /// the document the request submitted — which is the failure class whose record carries
    /// no `requestParameters` and no `responseElements`, because the request reached no
    /// operation to be dispatched with them
    /// ([`crate::management_events::recorded_request_parameters`]).
    ///
    /// One question rather than one per reason a call was not dispatched: a record cannot
    /// report the two differently, so a service answers for both here — a caller that may not
    /// perform the action, and one whose document this API will not take. It is what lets a
    /// reader of event history tell a change that was submitted from one that was turned away
    /// at the door.
    ///
    /// The default is NONE, which is the honest answer for a service whose refusals are all
    /// reached by the operation itself: a resource that is not there, a trust or resource
    /// policy that does not admit the request, a name the account already holds, a quota, a
    /// credential the operation checked — each a call that WAS dispatched, so its record
    /// carries what it was dispatched with. A service states this only for the refusals its
    /// own pre-dispatch gates answer, because WHERE a refusal is decided is a fact about that
    /// service and not about the status: two services answer the same 403, or the same 400,
    /// for refusals decided in different places.
    ///
    /// `operation` is the modelled name of the operation the call was made to, because
    /// which refusals a service decides before dispatch can be the OPERATION's fact rather
    /// than the error code's: one code covers both a gate's decision and a refusal a
    /// particular handler reaches of its own. `shape_name` and `http_status` are the error's
    /// own, exactly as the record reports them
    /// ([`crate::management_events::recorded_failure`]).
    fn stopped_before_dispatch(
        &self,
        operation: &str,
        shape_name: &str,
        http_status: u16,
    ) -> bool {
        let _ = (operation, shape_name, http_status);
        false
    }

    /// How this service's CONTROL PLANE classifies a refusal for CloudTrail: the
    /// `errorCode` and `errorMessage` a record of the refused call carries.
    ///
    /// The code a record carries is the one the SERVING control plane hands CloudTrail, and
    /// that is not something the error channel can answer: a record's `errorCode` is not
    /// modelled anywhere, so whether a control plane propagates the exception its caller was
    /// answered with is a fact about that API. The default is to propagate — the fault
    /// shape's own name and the caller's own sentence, which is what almost every service's
    /// records carry — and a control plane that hands CloudTrail a classification of its own
    /// instead answers this with that classification, so a client keying on `errorCode`
    /// reads the same buckets the real API produces.
    ///
    /// Asked for every refusal this service records, whichever layer worded it: one the
    /// handler answered ([`AuditedOperation`]) and one refused ahead of dispatch
    /// ([`hold_refused`]) are classified the same way, so one API cannot report two
    /// classifications for one refusal.
    fn recorded_refusal(&self, refusal: AuditedRefusal<'_>) -> (String, String) {
        (
            refusal.error_code.to_string(),
            refusal.error_message.to_string(),
        )
    }

    /// Whether a DATA event's record carries what the call ANSWERED, as its
    /// `responseElements`.
    ///
    /// CloudTrail decides this per API, exactly as it decides which members a record
    /// withholds ([`Self::withheld_from`]): a call that reaches into one resource's
    /// CONTENTS mostly answers that resource's own data, which such a record does not
    /// carry — so the default is `false`, and nothing is rendered for it.
    ///
    /// A service answers `true` for an operation whose record DOES report what the call
    /// answered, which is the case when that answer is not the resource's data but the
    /// IDENTIFIER of the work the call handed out — the thing a reader of the trail
    /// correlates the record with. Such a service states member by member what that
    /// document still withholds.
    fn records_data_event_answer(&self, operation: &str) -> bool {
        let _ = operation;
        false
    }

    /// The members this service's records leave OUT entirely: no key for them at all,
    /// rather than a key carrying the redaction literal.
    ///
    /// Which of the two withholdings a service's records use is the SERVING API's, not
    /// this wrapper's: the default is none, so a service states only the members its own
    /// records omit (see [`WithheldFromRecord`]).
    fn omitted_members(&self) -> &'static [&'static str] {
        &[]
    }

    /// What a record of a call to `operation` does not carry the values of, as the one walk
    /// over an input, an output or a failure takes it.
    ///
    /// The default is the two sets above, which answer for every operation of the service —
    /// the right answer wherever a member NAME means the same thing on each of them.
    ///
    /// A service overrides it when that is not so: one model marks the same member name
    /// `@sensitive` on one operation and not on another (a token's own attributes against an
    /// event's), so a set stated once for the service would either withhold a value the
    /// serving API records or record one it withholds. It also carries the LITERAL the mask
    /// is spelled with, for a service whose records write it its own way
    /// ([`WithheldFromRecord::redacted_as`]).
    fn withheld_from(&self, operation: &str) -> WithheldFromRecord<'static> {
        let _ = operation;
        WithheldFromRecord {
            redacted: self.sensitive_members(),
            omitted: self.omitted_members(),
            redacted_as: None,
        }
    }

    /// The document FORM this service's records name their members in: CloudTrail's
    /// lower-first-letter spelling of the model by default
    /// ([`RecordedDocumentForm::ModelledMembers`]), which is what almost every service's
    /// records use.
    ///
    /// A service overrides it where its own records echo the document the request carried
    /// instead — a JSON API whose records name each member as its wire does
    /// ([`RecordedDocumentForm::JsonMembers`]). It answers for the parameters, the answer and
    /// a refusal's detail together, so one record cannot name a request member one way and a
    /// response member another.
    fn recorded_document_form(&self) -> RecordedDocumentForm {
        RecordedDocumentForm::ModelledMembers
    }

    /// What this service's records carry for a BLOB member
    /// ([`crate::management_events::RecordedBlobForm`]).
    ///
    /// The default is the payload reading — the blob's size and never its bytes — which is
    /// what a record of a call that carries CONTENTS reports. A service whose blob members
    /// are parameters of the call, riding its own document as base64 text, answers with that
    /// form instead, because the record of such a call reports the document the request
    /// carried.
    fn recorded_blob_form(&self) -> crate::management_events::RecordedBlobForm {
        crate::management_events::RecordedBlobForm::Size
    }

    /// The document this service's records carry as `requestParameters`, from the members
    /// the call carried rendered against the input shape.
    ///
    /// The default is that document unchanged, which is what a record carries for a call
    /// whose every member travels as the shape declares it. A service overrides it where its
    /// own WIRE carries a member differently from the shape: a member the model binds to the
    /// query string is recorded as that query string carried it, and a query parameter that
    /// occurred once carried one value rather than a one-element list.
    ///
    /// `ctx` is the request being served, for the service whose records report a parameter of
    /// the call that the call's own members do not carry: a value the serving API takes off
    /// the CREDENTIAL the request was signed with, which the caller never submitted and no
    /// rendering of the input can hold. Such a service reads it here, where the request is
    /// still in reach, rather than from the handler — the document is rendered before the
    /// handler runs, because the handler consumes the input.
    fn recorded_parameters(
        &self,
        operation: &str,
        rendered: serde_json::Value,
        ctx: &OperationContext<'_>,
    ) -> serde_json::Value {
        let _ = (operation, ctx);
        rendered
    }

    /// What this service's records carry as `responseElements`: what the call ANSWERED.
    ///
    /// The default is CloudTrail's own rule — the output of a mutating call that succeeded,
    /// and nothing for a read or for a call that failed ([`RecordedAnswer::answered`] is
    /// already `None` for those). An output that declares no member answered nothing to
    /// report, and the record carries no `responseElements` for it rather than an empty
    /// document: that holds for every recorder, so it is applied where a record is rendered
    /// ([`crate::management_events::ServedApiCall::response_elements`]) rather than here.
    ///
    /// A service overrides it for what its own answers are: one whose failure is a DOCUMENT
    /// its clients read the refusal out of records that document, because it is what the call
    /// answered.
    fn recorded_answer(&self, answer: RecordedAnswer<'_>) -> Option<serde_json::Value> {
        answer.answered
    }

    /// The response as it is sent, and the ONE id it names its request by — the record's
    /// `requestID`.
    ///
    /// The default is the shared rule ([`crate::query_error_envelope::named_request`]),
    /// which reads and reports the id in the form almost every AWS service spells its ids
    /// in. A service whose ids have a FORM of its own answers this with that form's reader
    /// ([`crate::query_error_envelope::named_request_as`]), because the id a record carries
    /// must be the one the CALLER was answered under: a reader that does not recognise this
    /// service's spelling would report a record naming a request nobody ever saw.
    fn names_the_request(&self, resp: RtResponse) -> (RtResponse, String) {
        named_request(resp)
    }
}

/// The failure a refused call was answered with, handed to the serving control plane so it
/// can say how its own records CLASSIFY it ([`AuditedService::recorded_refusal`]).
pub struct AuditedRefusal<'a> {
    /// The modelled name of the operation the refused call was made to, because which
    /// classification an API hands CloudTrail can be the operation's fact and not only the
    /// error's.
    pub operation: &'a str,
    /// The fault shape's own name — the code the caller's error channel carried.
    pub error_code: &'a str,
    /// The text that went with it.
    pub error_message: &'a str,
}

/// What one served call ANSWERED, as the serving service reports it
/// ([`AuditedService::recorded_answer`]).
pub struct RecordedAnswer<'a> {
    /// The modelled name of the operation that served the call.
    pub operation: &'a str,
    /// The parameters the call was DISPATCHED with, as the record carries them
    /// ([`AuditedService::recorded_parameters`]) — so a service whose answer names a resource
    /// the call's own parameters identify can resolve it without being handed the request a
    /// second time.
    pub request_parameters: &'a serde_json::Value,
    /// The Region the call was served in ([`AuditedService::served_region`]), which is what
    /// places a REGIONAL resource those parameters name.
    pub region: &'a str,
    /// The call's own output rendered against its schema, for a MUTATING call that
    /// succeeded; `None` for a read (whose answer is the state it reported), for a data
    /// event, and for a call that failed.
    pub answered: Option<serde_json::Value>,
    /// The failure the caller was answered with, for a call that was refused.
    pub refused_with: Option<RecordedFailure<'a>>,
}

/// The failure a refused call was answered with, as a record reports it.
pub struct RecordedFailure<'a> {
    /// The fault shape's own name — the record's `errorCode`.
    pub error_code: &'a str,
    /// The text that went with it — the record's `errorMessage`.
    pub error_message: &'a str,
    /// What renders the fault shape's OTHER members, read through [`Self::detail`].
    detail: &'a (dyn Fn() -> serde_json::Map<String, serde_json::Value> + 'a),
}

impl RecordedFailure<'_> {
    /// The fault shape's OTHER members, rendered against its schema and withheld exactly as
    /// the parameters are: everything a client reads about the refusal beside its text.
    ///
    /// Rendered ON DEMAND, so a service whose records carry no document for a refusal — which
    /// is almost all of them — never renders one. That is not only a saving: a service's own
    /// error serializer may read a request-scoped note that the RESPONSE is meant to spend
    /// (the bucket a bucket-scoped S3 document names), and a recorder that rendered every
    /// failure would spend it first.
    #[must_use]
    pub fn detail(&self) -> serde_json::Map<String, serde_json::Value> {
        (self.detail)()
    }
}

/// Whether a call only REPORTED state, as CloudTrail stamps an event's `readOnly` — the
/// one fact about a call that the operation's own semantics decide, so it is stated per
/// operation where the table is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallKind {
    /// The call reports state and changes none of it; `readOnly` is true and, as
    /// CloudTrail does for a read, the record carries no `responseElements`.
    Reporting,
    /// The call changes the account's resources; `readOnly` is false and the record
    /// carries what the response answered with.
    Mutating,
}

impl CallKind {
    /// The event's `readOnly`.
    fn read_only(self) -> bool {
        matches!(self, Self::Reporting)
    }
}

/// Which CLASS of CloudTrail event a served call is, which is what decides WHERE its record
/// goes — the one difference between the two rows an audited table can hold.
///
/// It is not a property of the wrapper: an account's API calls are classed by CloudTrail
/// itself, and the two classes are delivered to different readers
/// ([`crate::management_events`], [`crate::data_events`]), so the class is stated per
/// operation where the table is built, beside that operation's read/write kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordedAs {
    /// A MANAGEMENT event: the control-plane call of a service, recorded in event history
    /// where `LookupEvents` reports it, published onto the default event bus, and written
    /// into every logging trail's bucket.
    Management,
    /// A DATA event: a call on the CONTENTS of one resource, written into the bucket of each
    /// trail whose event selectors admit it and nowhere else — never event history, and
    /// never the `AWS API Call via CloudTrail` channel.
    Data,
}

/// One modelled operation served audited.
///
/// Built by [`AuditedTable::serve`], or — for a service whose DATA-plane operations alone
/// are audited, each already served behind wrappers of that service's own — by
/// [`AuditedOperation::data_event`].
pub struct AuditedOperation<O, S> {
    /// The operation that serves the call.
    operation: O,
    /// The service that records it.
    service: Arc<S>,
    /// What this operation's own semantics make of the call.
    kind: CallKind,
    /// Which class of event CloudTrail records this operation's calls as, and so which
    /// reader the record the handler holds is held for.
    recorded_as: RecordedAs,
    /// The protocol envelope the framework renders a pre-dispatch failure of this
    /// operation in — the same value the generated shim passes.
    pre_dispatch: PreDispatchProtocol<'static>,
}

impl<O: Operation, S: AuditedService> AuditedOperation<O, S> {
    /// `operation` served as a DATA event of the resource it acts on, as a call of `kind`,
    /// recording into `service` and rendering a pre-dispatch failure in `pre_dispatch` —
    /// the service's own protocol envelope, the same value its generated per-operation shim
    /// passes.
    ///
    /// What [`AuditedTable::serves_data_event`] files, handed over as a VALUE instead: a
    /// service whose data-plane operations are already served behind wrappers of its own
    /// composes them around this one and files the result itself, so one operation is served
    /// once rather than twice. The record this builds is still DELIVERED by the layer that
    /// takes it ([`crate::data_events::DeliveringDataEvents`]), which such a service wraps
    /// outermost for the reason that module gives.
    pub fn data_event(
        operation: O,
        service: Arc<S>,
        kind: CallKind,
        pre_dispatch: PreDispatchProtocol<'static>,
    ) -> Self {
        Self {
            operation,
            service,
            kind,
            recorded_as: RecordedAs::Data,
            pre_dispatch,
        }
    }
}

impl<O: Operation, S: AuditedService> Operation for AuditedOperation<O, S> {
    type Input = O::Input;
    type Output = O::Output;
    type Error = O::Error;

    const NAME: &'static str = O::NAME;
    const INPUT_SCHEMA: &'static aws_smithy_schema::Schema = O::INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static aws_smithy_schema::Schema = O::OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = O::SUCCESS_STATUS;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // The input is rendered BEFORE the handler runs, because the handler consumes it;
        // the document is what the request carried, which is what a record reports — in the
        // form the serving service's own wire carried it
        // ([`AuditedService::recorded_parameters`]). The rendering itself names no operation
        // type ([`recorded_parameters_of`]), so it is compiled once for this workspace
        // rather than once per operation served audited.
        let request_parameters = recorded_parameters_of(
            &*self.service,
            O::NAME,
            &input,
            O::INPUT_SCHEMA,
            self.withheld(),
            ctx,
        );
        // The wrapped handler's future is awaited through a POINTER rather than held inside
        // this one. Every layer above an audited operation is compiled once per operation
        // around the future this `handle` returns, so a future carrying the whole handler's
        // state inline makes each of those layers as large as the handler is — for every
        // operation of every service a binary links. Pinning it on the heap keeps what the
        // layers above move and drop to one pointer, which is what holds the compiled size of
        // a binary linking every service of this workspace to a count of its services rather
        // than of their handlers' state machines.
        let outcome = Box::pin(self.operation.handle(input, ctx)).await;
        // What the handler reported about the call beside its parameters, taken here — in
        // the same breath as the handler's return — so it is written onto the record of the
        // call that reported it and onto no other.
        let additional_event_data = taken_additional_data();
        if let Some(call) =
            self.served_call(&request_parameters, additional_event_data, ctx, &outcome)
        {
            hold_for_its_reader(self.recorded_as, call);
        }
        outcome
    }
}

/// The document a record carries as its `requestParameters`: the members the call carried,
/// rendered against the input shape and then put in the form the serving service's own wire
/// carried them ([`AuditedService::recorded_parameters`]).
///
/// It names no operation TYPE — the input arrives as the schema-driven walk's own trait
/// object and the schema beside it — so one copy of this body serves every operation of
/// every service in this workspace instead of one copy per operation.
fn recorded_parameters_of(
    service: &dyn AuditedService,
    operation: &'static str,
    input: &dyn ::aws_smithy_schema::serde::SerializableStruct,
    schema: &'static ::aws_smithy_schema::Schema,
    withheld: WithheldFromRecord<'_>,
    ctx: &OperationContext<'_>,
) -> serde_json::Value {
    let rendered = recorded_shape_as(
        input,
        schema,
        withheld,
        service.recorded_document_form(),
        service.recorded_blob_form(),
    );
    service.recorded_parameters(operation, rendered, ctx)
}

/// Hold the record of one served call for the reader its event CLASS belongs to.
///
/// Held, not written: the record names the request by the id the caller is answered under,
/// and the response that states it does not exist yet. This is the LAST thing the handler
/// above does, with nothing awaited after it, which is what `PENDING_RECORD` relies on —
/// and what the data-event slot relies on in exactly the same way.
fn hold_for_its_reader(recorded_as: RecordedAs, call: ServedApiCall) {
    match recorded_as {
        RecordedAs::Management => hold_record(call),
        RecordedAs::Data => {
            crate::data_events::hold_data_event(call, ::std::time::SystemTime::now())
        }
    }
}

impl<O: Operation, S: AuditedService> AuditedOperation<O, S> {
    /// What this service's records do not carry the values of, as the one walk over an
    /// input or an output takes it: the service's own answer for THIS operation
    /// ([`AuditedService::withheld_from`]).
    ///
    /// Inlined: it names the operation only to pass its NAME on.
    #[inline(always)]
    fn withheld(&self) -> WithheldFromRecord<'static> {
        self.service.withheld_from(O::NAME)
    }

    /// The record of the call just served, or `None` when it was refused as not
    /// implemented (so nothing was served at all).
    ///
    /// `additional_event_data` is what the handler reported about the call beside its
    /// parameters ([`report_additional_event_data`]), for the services whose records carry
    /// one.
    ///
    /// This body is the READ alone, and it reads as little as a read can: it takes off the
    /// operation's own types the three things only they can answer — whether the outcome
    /// answered a document and under which schema, the fault shape its error channel carried
    /// with that shape's schema, name, status and sentence — and hands them over as plain
    /// data. Everything it then DECIDES about them, including the record's own classification
    /// of the code and sentence, is [`served_api_call_of`], which names no operation type, so
    /// one copy of that code serves every wrapped operation of every service instead of one
    /// copy per operation. Keeping this body short is what keeps the size of a binary linking
    /// every service of this workspace a count of its services rather than of their
    /// operations: this one is compiled once per operation served audited.
    ///
    /// It is a frame of its OWN rather than part of the handler above: folding the two into
    /// one body was measured to grow a linked binary, because what the handler's own future
    /// then has to carry across its await grows with it.
    fn served_call(
        &self,
        request_parameters: &serde_json::Value,
        additional_event_data: Option<serde_json::Value>,
        ctx: &OperationContext<'_>,
        outcome: &Result<O::Output, O::Error>,
    ) -> Option<ServedApiCall> {
        // ONE read of the error channel, in one pass rather than through a closure per field:
        // every copy of this body is per-operation code, so what it takes off the operation's
        // own types is taken once and handed on as plain data.
        let read = outcome.as_ref().err().map(|error| ReadRefusal {
            shape_name: error.shape_name(),
            http_status: error.http_status(),
            // The sentence is handed over as the fault shape ITSELF, to be written where the
            // record asks for it: rendering it here would compile one more formatting of one
            // more type into every operation served audited.
            stated: error,
            detail: error.as_serializable(),
            schema: error.variant_schema(),
        });
        // The document the record reports for a mutating call that succeeded, as the walk
        // that renders it takes it: the output itself and its schema, rendered where the
        // body below asked for it rather than here.
        let answered = match (self.kind, outcome.as_ref().ok()) {
            (CallKind::Mutating, Some(output)) => Some((
                output as &dyn ::aws_smithy_schema::serde::SerializableStruct,
                O::OUTPUT_SCHEMA,
            )),
            _ => None,
        };
        served_api_call_of(
            ServedCall {
                service: &*self.service,
                operation: O::NAME,
                kind: self.kind,
                recorded_as: self.recorded_as,
            },
            self.withheld(),
            request_parameters,
            additional_event_data,
            ctx,
            answered,
            read,
        )
    }
}

/// What a refused call's own error channel carried, read off the operation's types and handed
/// to [`served_api_call_of`] as plain data: the fault shape's name, status and sentence, and
/// the shape itself with its schema so the detail can be rendered where the record asks for
/// it.
///
/// What the record MAKES of them — the code and sentence it reports, and whether the failure
/// is an event at all — is decided where it is used, so none of that deciding is compiled per
/// operation. The fault is read field by field rather than handed over as ONE trait object
/// because every variant's own reader would then have to be reachable through a vtable, which
/// was measured to cost a linked binary more than the five reads above save it.
struct ReadRefusal<'a> {
    shape_name: &'a str,
    http_status: u16,
    /// The fault shape as the one thing the sentence is read off it through, so the sentence
    /// is written by the body that uses it rather than by per-operation code.
    stated: &'a dyn ::std::fmt::Display,
    detail: &'a dyn ::aws_smithy_schema::serde::SerializableStruct,
    schema: &'a ::aws_smithy_schema::Schema,
}

/// The record of one served call, built from what the operation's own types already answered,
/// or `None` when the call was refused as not implemented, so nothing was served at all.
///
/// It names no operation TYPE: the two documents a record may carry arrive as the
/// schema-driven walk's own trait object plus the schema beside it, the refusal's own facts as
/// plain data ([`ReadRefusal`]), and the renderers the assembling body asks for are built
/// HERE, so all of it is compiled once for this workspace rather than once per operation
/// served audited.
fn served_api_call_of(
    call: ServedCall<'_>,
    withheld: WithheldFromRecord<'_>,
    request_parameters: &serde_json::Value,
    additional_event_data: Option<serde_json::Value>,
    ctx: &OperationContext<'_>,
    answered: Option<(
        &dyn ::aws_smithy_schema::serde::SerializableStruct,
        &::aws_smithy_schema::Schema,
    )>,
    read: Option<ReadRefusal<'_>>,
) -> Option<ServedApiCall> {
    // A call the scaffold refused as not implemented reached no implementation, so it is no
    // event at all.
    if read.as_ref().is_some_and(|refusal| {
        refusal.shape_name == NOT_IMPLEMENTED_SHAPE_NAME
            && refusal.http_status == NOT_IMPLEMENTED_STATUS
    }) {
        return None;
    }
    // The code and the sentence the CALLER was answered with, which is what the service's own
    // answer reports ([`AuditedService::recorded_answer`]) — read through the words that name
    // no operation type ([`crate::management_events::recorded_failure_of`]).
    let (answered_code, answered_message) = read.as_ref().map_or((None, None), |refusal| {
        recorded_failure_of(refusal.shape_name, &refusal.stated.to_string())
    });
    let refused = read
        .as_ref()
        .map(|refusal| (refusal.shape_name, refusal.http_status));
    // Both documents are rendered only where the assembling body asks for them, exactly as
    // before: the walk happens inside these closures and nowhere else. Both are rendered in
    // the form THIS service's records name their members in, which is the form its parameters
    // were rendered in above.
    let form = call.service.recorded_document_form();
    let blobs = call.service.recorded_blob_form();
    let answered_document = move || {
        answered.map(|(output, schema)| recorded_shape_as(output, schema, withheld, form, blobs))
    };
    let detail = move || {
        read.as_ref().map_or_else(serde_json::Map::new, |refusal| {
            recorded_detail_as(refusal.detail, refusal.schema, withheld, form, blobs)
        })
    };
    Some(call.record(
        request_parameters,
        additional_event_data,
        ctx,
        Answered {
            answered: &answered_document,
            answered_code,
            answered_message,
            refused,
            detail: &detail,
        },
    ))
}

/// One served call, as far as the body that assembles its record is concerned: the service
/// that records it, and the three facts about the operation that served it which are plain
/// data rather than types.
///
/// It exists so that body names no operation TYPE: everything about the call that only the
/// operation's own types can answer — the document its output renders as, and the code,
/// status and detail its error channel carried — is read by
/// [`AuditedOperation::served_call`] and handed over as [`Answered`]. One service serves
/// many operations, so this is what keeps the size of a binary linking every service of
/// this workspace a count of its SERVICES rather than of their operations.
struct ServedCall<'a> {
    /// The service that records the call, reached as the TRAIT: the body below asks nothing
    /// else of it, so one copy of that body serves every recording service of this workspace
    /// instead of one copy per service.
    service: &'a dyn AuditedService,
    /// The modelled name of the operation that served it — `O::NAME`, which every lookup
    /// this service's own tables make is keyed by.
    operation: &'static str,
    /// What that operation's own semantics make of the call.
    kind: CallKind,
    /// Which class of event CloudTrail records the call as.
    recorded_as: RecordedAs,
}

/// What the served call ANSWERED, read off the operation's own types by the caller and
/// handed over as plain data and two renderers.
struct Answered<'a> {
    /// The output document the record reports for a mutating call that succeeded, or `None`
    /// — asked for only where the record carries one.
    answered: &'a (dyn Fn() -> Option<serde_json::Value> + 'a),
    /// The error code the CALLER was answered with, for a call that was refused.
    answered_code: Option<String>,
    /// The sentence that went with it.
    answered_message: Option<String>,
    /// The refusal's own shape name and HTTP status, for a call that was refused — what
    /// decides WHERE the refusal was made ([`AuditedService::stopped_before_dispatch`]).
    refused: Option<(&'a str, u16)>,
    /// The fault shape's other members, rendered on demand ([`RecordedFailure::detail`]).
    detail: &'a (dyn Fn() -> serde_json::Map<String, serde_json::Value> + 'a),
}

impl ServedCall<'_> {
    /// The record of the call just served.
    fn record(
        &self,
        request_parameters: &serde_json::Value,
        additional_event_data: Option<serde_json::Value>,
        ctx: &OperationContext<'_>,
        outcome: Answered<'_>,
    ) -> ServedApiCall {
        let Answered {
            answered,
            answered_code,
            answered_message,
            refused,
            detail,
        } = outcome;
        let region = self
            .service
            .served_region(self.operation, request_parameters, ctx);
        // What the HANDLER reported stands; a service that reports the same field off the
        // request itself answers it where nothing reported one
        // ([`AuditedService::additional_event_data`]).
        let additional_event_data = additional_event_data.or_else(|| {
            self.service
                .additional_event_data(self.operation, request_parameters, &region)
        });
        // "responseElements" is what the call ANSWERED with, which the serving service
        // reports ([`AuditedService::recorded_answer`]): the output of a mutating call by
        // default, and nothing for a read — CloudTrail records a read with a null
        // `responseElements`. A DATA event carries one only where the serving API reports
        // it ([`AuditedService::records_data_event_answer`]): what such a call answers is
        // mostly the contents of the resource it acted on, and CloudTrail logs the call on
        // those contents rather than the data itself — the same reason the payload a data
        // call carried is withheld.
        let records_answer = match self.recorded_as {
            RecordedAs::Data => self.service.records_data_event_answer(self.operation),
            RecordedAs::Management => true,
        };
        let response_elements = match records_answer {
            false => None,
            true => self.service.recorded_answer(RecordedAnswer {
                operation: self.operation,
                request_parameters,
                region: &region,
                answered: answered(),
                refused_with: refused.map(|_| RecordedFailure {
                    error_code: answered_code.as_deref().unwrap_or_default(),
                    error_message: answered_message.as_deref().unwrap_or_default(),
                    detail,
                }),
            }),
        };
        // How the SERVING control plane classifies the refusal for CloudTrail, which is not
        // always the exception the caller read ([`AuditedService::recorded_refusal`]).
        let (error_code, error_message) = match (&answered_code, &answered_message) {
            (Some(code), Some(message)) => {
                let (code, message) = self.service.recorded_refusal(AuditedRefusal {
                    operation: self.operation,
                    error_code: code,
                    error_message: message,
                });
                (Some(code), Some(message))
            }
            // A call that was SERVED carries neither key.
            _ => (None, None),
        };
        // WHERE the refusal was decided, which the serving service answers: a call its
        // permission check stopped, or one whose document its validation would not take,
        // reached no operation — so there is nothing it was dispatched with to record.
        let stopped_before_dispatch = refused.is_some_and(|(shape_name, status)| {
            self.service
                .stopped_before_dispatch(self.operation, shape_name, status)
        });
        let caller = crate::management_events::recorded_caller(ctx.parts());
        // WHO made this call, and as WHOSE identity: a call another service of this emulator
        // made while carrying out a call of this caller's states both
        // ([`crate::invoking_service`]).
        let invoking = crate::invoking_service::invoking_service(ctx.parts());
        // The session the credential belongs to, when the call was made with one: a session
        // knows its own principal type, id and name, so those come from it rather than from
        // the access-key prefix the request carried. A call a service made AS a role it
        // assumed is that role's session, whatever credential the in-process request
        // presented — the identity CloudTrail attributes such a call to.
        let session = invoking
            .as_ref()
            .and_then(|invoking| invoking.acting_as.clone())
            .or_else(|| {
                caller
                    .access_key_id
                    .as_deref()
                    .and_then(|access_key_id| self.service.recorded_session(access_key_id))
            });
        ServedApiCall {
            // The name CloudTrail publishes this operation's calls under, which the serving
            // service spells ([`AuditedService::event_name_of`], handed the parameters the
            // call was dispatched with, because a service whose records name a call after
            // what it DID names it after what the call addressed too); every other lookup
            // below stays on the MODELLED name, because that is what this service's own
            // tables are keyed by.
            event_name: self
                .service
                .event_name_of(self.operation, request_parameters),
            event_source: self.service.event_source().to_string(),
            read_only: self.kind.read_only(),
            access_key_id: caller.access_key_id,
            user_name: session
                .as_ref()
                .map_or(caller.user_name, |session| session.user_name.clone()),
            principal_type: session.as_ref().map_or_else(
                || caller.principal_type.to_string(),
                |session| session.principal_type.clone(),
            ),
            // The unique id of the IAM entity a LONG-TERM credential speaks for is IAM's to
            // mint, and a serving service resolves none, so such a record leaves it out
            // rather than naming a principal nothing resolves. A session's own principal id
            // is the session's, and the directory holds it.
            principal_id: session.as_ref().map(|session| session.principal_id.clone()),
            // A call signed with an AWS credential was authenticated by this account, not
            // by an external provider.
            identity_provider: None,
            // The caller served through this wrapper made the call itself, unless another
            // service of this emulator made it through the in-process callback while
            // carrying out a call of that caller's, which is the one fact that tells the two
            // apart ([`crate::invoking_service`]). A call one service makes against
            // another's STATE rather than through its front door is recorded by
            // [`crate::on_behalf_of_calls`], which names the service that made it the same
            // way.
            invoked_by: invoking.map(|invoking| invoking.principal),
            session,
            account_id: self.service.account_id(),
            user_agent: crate::management_events::recorded_user_agent(ctx.parts()),
            // The transport the call arrived over, read off the request being served: the
            // protocol version and the cipher suite its connection settled on, and the host
            // the client itself addressed.
            transport: crate::recorded_transport::recorded_transport(ctx.parts()),
            // The resources the call acted on — NONE for a call the serving API stopped
            // before it was dispatched, exactly as a refusal recorded by [`hold_refused`]
            // names none: such a call reached no operation, so it referenced, read and
            // touched no resource, and a record that names one would contradict the very
            // parameters it reports as absent. Every call the operation DID reach names
            // what it addressed, a refusal the operation answered of its own included.
            resources: match stopped_before_dispatch {
                true => Vec::new(),
                false => self.service.resources_answered(
                    self.operation,
                    request_parameters,
                    response_elements.as_ref(),
                    &region,
                ),
            },
            aws_region: region,
            // The parameters the call was DISPATCHED with, and none for a call the serving
            // API stopped before it was dispatched at all (see
            // [`recorded_request_parameters`]).
            request_parameters: recorded_request_parameters(
                request_parameters.clone(),
                stopped_before_dispatch,
            ),
            response_elements,
            additional_event_data,
            error_code,
            error_message,
        }
    }
}

impl<O, S> ErasedOperation for AuditedOperation<O, S>
where
    O: Operation + ErasedOperation,
    S: AuditedService,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The framework's own per-request sequence, driven with THIS wrapper as the
        // operation: the handler it calls is the wrapped one, so nothing about the wire
        // changes and the record is built inside the typed call. The record the handler
        // holds is written by [`RecordedCall`], which is what the table serves this
        // operation behind.
        //
        // The sequence's own future is boxed DIRECTLY rather than awaited inside a further
        // `async` block: this body is compiled once per operation served audited, and an
        // enclosing block that does nothing but await one future is one more state machine
        // per operation in the binary that links every service of this workspace.
        Box::pin(smithy_server_runtime::run_operation_http(
            self,
            svc,
            req,
            ctx,
            self.pre_dispatch,
        ))
    }

    #[inline(always)]
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped operation's modelled schemes: wrapping must not change which
        // credentials sign a call. Inlined, because passing the question on is all it does.
        self.operation.auth_schemes()
    }
}

/// One call served and then RECORDED: whatever the table serves for an operation, with the
/// record its handler held written once the response that answers the call exists.
///
/// It is the OUTERMOST layer of every row of an [`AuditedTable`], and the record is written
/// here rather than inside [`AuditedOperation`] for one reason: an operation may be served
/// behind one more wrapper ([`AuditedTable::serve_behind`]), and such a wrapper drives the
/// framework's sequence itself — the audited operation's own `run` is then never called,
/// while this one always is. So the record is written exactly once per served call, after
/// the response has been rendered by every layer that renders it, which is the only moment
/// the id the caller is answered under is known.
pub struct RecordedCall<S> {
    /// What serves the call: the audited operation, or a wrapper around it, reached as the
    /// one trait this layer asks of it. Boxed rather than held by type, so neither this
    /// struct's size nor the code of its `run` depends on WHICH wrapper serves the call:
    /// one copy of both serves every operation of a service instead of one copy per
    /// operation, which is what keeps the binary that links every service of this
    /// workspace inside its link budget.
    inner: Box<dyn ErasedOperation>,
    /// The service that records it.
    service: Arc<S>,
}

impl<S> RecordedCall<S> {
    /// Serve `inner` with the management event its handler HELD
    /// ([`hold_management_event`]) recorded and delivered through `service`.
    ///
    /// What a service whose handlers build their own records wires its operations behind,
    /// outermost: [`AuditedTable`] files every row behind this same layer, so one and the
    /// same code writes the record and makes the deliveries either way.
    pub fn new(inner: impl ErasedOperation + 'static, service: Arc<S>) -> Self {
        Self {
            inner: Box::new(inner),
            service,
        }
    }
}

impl<S: AuditedService> ErasedOperation for RecordedCall<S> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // What serves the call is reached as [`ErasedOperation`], which is the one thing
        // this layer asks of it, so the body below names no wrapper type and is compiled
        // once per SERVICE rather than once per operation served through it.
        recorded_run(&*self.service, &*self.inner, svc, req, ctx)
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The served operation's modelled schemes: recording must not change which
        // credentials sign a call.
        self.inner.auth_schemes()
    }
}

/// Serve `inner` and then write the record its handler HELD, as [`RecordedCall`] does it.
///
/// `service` is reached as the TRAIT for the reason [`ServedCall`] states: this body asks
/// nothing else of it, so it is compiled once rather than once per recording service.
fn recorded_run<'r>(
    service: &'r dyn AuditedService,
    inner: &'r dyn ErasedOperation,
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
) -> BoxFuture<'r, RtResponse> {
    Box::pin(async move {
        // Whatever this thread may still hold belongs to no call this run serves (see
        // `PENDING_RECORD`): cleared before the slot is used, so a record cannot be
        // named on another call's response.
        forget_any_unanswered();
        let resp = inner.run(svc, req, ctx).await;
        let pending = taken_record();
        // The record is written only now, because its `requestID` is the id the CALLER
        // is answered under, and that id is the rendered response's — read in the form
        // the serving service spells its ids in
        // ([`AuditedService::names_the_request`]). A response the renderer named no
        // request in is named one here, which every layer outside this one then reports
        // unchanged, so the record and the caller can never hold two ids for one call.
        let (resp, answered_as) = service.names_the_request(resp);
        if let Some(call) = pending {
            // The record, and — while the account's CloudTrail is logging calls of its
            // kind — the event that same record is fanned out onto the default event bus
            // as and the log file each logging trail receives it as. Every delivery is
            // made OUTSIDE the log's lock, after the response the caller gets has been
            // rendered, so it changes nothing about what this call answers.
            if let Some(delivered) = service.record(call, &answered_as) {
                delivered.deliver(ctx.parts(), ctx.callback()).await;
            }
        }
        resp
    })
}

/// The routing table a service serves its operations audited through: every operation
/// wrapped in [`AuditedOperation`] and served behind [`RecordedCall`], keyed by the routing
/// key the protocol resolves (the operation's own modelled name).
///
/// A service builds one in its `EmulatedService::new` and answers
/// `Service::override_operation` from it; [`serve`](Self::serve) takes one
/// already-constructed operation and files it under [`Operation::NAME`], so a wrapped
/// operation cannot land under a key the protocol never resolves.
pub struct AuditedTable<S> {
    table: OperationRoutingTable,
    service: Arc<S>,
    pre_dispatch: PreDispatchProtocol<'static>,
}

impl<S: AuditedService> AuditedTable<S> {
    /// An empty table recording into `service`, whose operations render a pre-dispatch
    /// failure in `pre_dispatch` — the service's own protocol envelope.
    pub fn new(service: Arc<S>, pre_dispatch: PreDispatchProtocol<'static>) -> Self {
        Self {
            table: OperationRoutingTable::new(),
            service,
            pre_dispatch,
        }
    }

    /// Serve `operation` audited, as a call of `kind`.
    ///
    /// INLINED, as the small bodies below are: it names the operation's own type and does
    /// nothing but build the wrapper and file it, so a copy of it per operation is a stack
    /// frame per operation of every service a binary links. The filing itself stays one copy
    /// per service ([`Self::file_served`]).
    #[inline(always)]
    pub fn serve<O: Operation + ErasedOperation>(
        &mut self,
        operation: O,
        kind: CallKind,
    ) -> &mut Self {
        let audited = self.audited(operation, kind, RecordedAs::Management);
        self.file(O::NAME, audited);
        self
    }

    /// Serve `operation` audited, as a call of `kind`, with the audited operation itself
    /// served behind ONE more wrapper — `wrap` is handed it, together with the envelope
    /// its pre-dispatch failures render in, and hands back what the table serves.
    ///
    /// The audited call stays INSIDE, which is the point of this variant over
    /// [`serve`](Self::serve) wrapped from the outside: a record reports the operation's
    /// OWN input and output, so a wrapper that changes how a response is rendered on the
    /// wire cannot change the document a lookup reports.
    ///
    /// `wrap`'s own `run` must not AWAIT anything after the framework sequence it drives:
    /// the record of the call is handed to [`RecordedCall`] across that resumption (see
    /// `PENDING_RECORD`), and a yield in between would leave it unwritten and reported.
    /// Rendering the response that sequence answered, which is what such a wrapper is for,
    /// awaits nothing.
    pub fn serve_behind<O, W>(
        &mut self,
        operation: O,
        kind: CallKind,
        wrap: impl FnOnce(AuditedOperation<O, S>, PreDispatchProtocol<'static>) -> W,
    ) -> &mut Self
    where
        O: Operation + ErasedOperation,
        W: ErasedOperation + 'static,
    {
        let audited = self.audited(operation, kind, RecordedAs::Management);
        let wrapped = wrap(audited, self.pre_dispatch);
        self.file(O::NAME, wrapped);
        self
    }

    /// `operation` as a call of `kind` of the event class `recorded_as`, recording into this
    /// table's service.
    ///
    /// Inlined into the row that builds it: constructing the wrapper is all it does.
    #[inline(always)]
    fn audited<O: Operation + ErasedOperation>(
        &self,
        operation: O,
        kind: CallKind,
        recorded_as: RecordedAs,
    ) -> AuditedOperation<O, S> {
        AuditedOperation {
            operation,
            service: Arc::clone(&self.service),
            kind,
            recorded_as,
            pre_dispatch: self.pre_dispatch,
        }
    }

    /// File what serves one operation under `name`, behind the layer that WRITES the record
    /// its handler held ([`RecordedCall`]) — so every row of this table records its call,
    /// whether or not the operation is served behind a wrapper of its own.
    ///
    /// This body names the wrapper's TYPE and so is compiled once per operation; everything
    /// it does beyond boxing that wrapper is [`Self::file_served`], which names no wrapper
    /// type and is compiled once per service. Boxing is all it does, so it is INLINED into the
    /// row that files it rather than left as a frame of its own.
    #[inline(always)]
    fn file<W: ErasedOperation + 'static>(&mut self, name: &'static str, inner: W) {
        self.file_served(name, Box::new(inner));
    }

    /// [`Self::file`] over an ALREADY BOXED operation: the half of the filing that names no
    /// wrapper type, so one copy of it serves every row of this table.
    fn file_served(&mut self, name: &'static str, inner: Box<dyn ErasedOperation>) {
        self.table.add_operation(
            name,
            Box::new(RecordedCall {
                inner,
                service: Arc::clone(&self.service),
            }),
        );
    }

    /// Serve `operation` audited as a REPORTING call ([`CallKind::Reporting`]).
    #[inline(always)]
    pub fn reports<O: Operation + ErasedOperation>(&mut self, operation: O) -> &mut Self {
        self.serve(operation, CallKind::Reporting)
    }

    /// Serve `operation` audited as a MUTATING call ([`CallKind::Mutating`]).
    #[inline(always)]
    pub fn mutates<O: Operation + ErasedOperation>(&mut self, operation: O) -> &mut Self {
        self.serve(operation, CallKind::Mutating)
    }

    /// Serve `operation` as a DATA event of the resource it acts on, as a call of `kind`:
    /// the record is built from the operation's own input and outcome exactly as every other
    /// row's is, and DELIVERED through `delivery` instead of being recorded in event history
    /// ([`crate::data_events`]).
    ///
    /// The row is filed behind [`crate::data_events::DeliveringDataEvents`] rather than
    /// behind [`RecordedCall`], which is the whole difference: a data event is not event
    /// history and is not published onto the default bus, so the only sink for it is the
    /// bucket of each trail whose event selectors admit it.
    ///
    /// The operation is still SERVED by this table, because CloudTrail's classification of a
    /// call says nothing about who serves it: a service with a data plane serves its data
    /// calls and its control-plane calls through one front door, and this is the row that
    /// keeps the class of each one stated in one place.
    pub fn serves_data_event<O, D>(
        &mut self,
        operation: O,
        kind: CallKind,
        delivery: &Arc<D>,
    ) -> &mut Self
    where
        O: Operation + ErasedOperation,
        D: crate::data_events::DataEventDelivery,
    {
        let audited = self.audited(operation, kind, RecordedAs::Data);
        self.table.add_operation(
            O::NAME,
            Box::new(crate::data_events::DeliveringDataEvents::new(
                audited,
                Arc::clone(delivery),
            )),
        );
        self
    }

    /// Serve `operation` as a DATA event exactly as [`serves_data_event`](Self::serves_data_event)
    /// does, with the delivering operation itself served behind ONE more wrapper — `wrap` is
    /// handed it, together with the envelope its pre-dispatch failures render in, and hands
    /// back what the table serves.
    ///
    /// The data-event counterpart of [`serve_behind`](Self::serve_behind), and it exists for the
    /// same reason: a service whose refusals are reworded by a layer that has to hold the REQUEST
    /// words them that way on every operation it serves, and an operation of its data plane is one
    /// of those. Without this, such a layer could be wrapped around a management row and not
    /// around a data row, so one operation of the service would word a refusal differently from
    /// the rest.
    ///
    /// The delivery stays INSIDE, for the reason [`serve_behind`](Self::serve_behind) states: the
    /// record is built from the operation's own input and outcome, so a wrapper that changes how a
    /// response is rendered on the wire cannot change the document a trail receives. `wrap`'s own
    /// `run` is under the same rule — it must not await anything after the framework sequence it
    /// drives.
    pub fn serves_data_event_behind<O, D, W>(
        &mut self,
        operation: O,
        kind: CallKind,
        delivery: &Arc<D>,
        wrap: impl FnOnce(
            crate::data_events::DeliveringDataEvents<AuditedOperation<O, S>, D>,
            PreDispatchProtocol<'static>,
        ) -> W,
    ) -> &mut Self
    where
        O: Operation + ErasedOperation,
        D: crate::data_events::DataEventDelivery,
        W: ErasedOperation + 'static,
    {
        let audited = self.audited(operation, kind, RecordedAs::Data);
        let delivering =
            crate::data_events::DeliveringDataEvents::new(audited, Arc::clone(delivery));
        self.table
            .add_operation(O::NAME, Box::new(wrap(delivering, self.pre_dispatch)));
        self
    }

    /// Serve `operation` audited as a MANAGEMENT call of `kind` — recorded in event history
    /// exactly as [`serve`](Self::serve) records it — with the DATA events that call also holds
    /// delivered through `delivery` ([`crate::data_events`]).
    ///
    /// The row for a call that is BOTH: an API call of the account, which event history holds,
    /// whose serving service answered it by reaching into the contents of one of its own
    /// resources — so the call is one management record and the reach into those contents is a
    /// data event of that resource, the two joined by the request id the caller was answered
    /// under. Either sink alone would lose one of them: event history holds no data event, and a
    /// trail's data-event selectors admit no management record.
    ///
    /// The delivery wrapper is OUTERMOST, which is what makes the composition safe: the records
    /// a call holds for it travel with the TASK serving that call
    /// ([`crate::data_events::hold_data_events`]), while the management record is handed to
    /// [`RecordedCall`] across a single poll (see `PENDING_RECORD`) — so the layer that may
    /// await after the handler returns has to be the one reading the task-local slot.
    pub fn serve_also_delivering_data_events<O, D>(
        &mut self,
        operation: O,
        kind: CallKind,
        delivery: &Arc<D>,
    ) -> &mut Self
    where
        O: Operation + ErasedOperation,
        D: crate::data_events::DataEventDelivery,
    {
        let audited = self.audited(operation, kind, RecordedAs::Management);
        let recorded = RecordedCall::new(audited, Arc::clone(&self.service));
        self.table.add_operation(
            O::NAME,
            Box::new(crate::data_events::DeliveringDataEvents::new(
                recorded,
                Arc::clone(delivery),
            )),
        );
        self
    }

    /// The table, for the service to hold and route from.
    #[must_use]
    pub fn finish(self) -> OperationRoutingTable {
        self.table
    }
}

/// A service's model-derived half, routing through its AUDITED operations.
///
/// Identity, the protocol and every framework-level error renderer come from the wrapped
/// definition untouched — nothing model-derived is restated here. The ONE thing this
/// wrapper answers differently is the routing table: it hands back the audited one, whose
/// keys are the same modelled operation names the generated table's are and whose
/// operations are the generated ones wrapped in the recorder. So every layer that resolves
/// an operation for a request — the router itself, and any envelope wrapper a service
/// serves its requests through — reaches the audited operation, and no request can be
/// served by a path that records nothing.
///
/// Generic over the definition rather than over an engine, so this crate names no service's
/// generated type; a service whose definition is itself wrapped (an error-envelope wrapper,
/// say) nests the two, with this one INSIDE, so the audited table is what the outer wrapper
/// routes from.
pub struct AuditedDefinition<D> {
    inner: D,
    audited: OperationRoutingTable,
}

impl<D: ErasedServiceDefinition> AuditedDefinition<D> {
    /// Wrap `inner`, routing through `audited` instead of `inner`'s own table.
    pub fn new(inner: D, audited: OperationRoutingTable) -> Self {
        Self { inner, audited }
    }
}

impl<D: ErasedServiceDefinition> ErasedServiceDefinition for AuditedDefinition<D> {
    fn identity(&self) -> &ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
        &self.audited
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        self.inner.routing_error_response(req)
    }

    fn framework_error_response(
        &self,
        error: ::aws_smithy_schema_server::ProtocolError,
        req: &RtRequest,
    ) -> RtResponse {
        self.inner.framework_error_response(error, req)
    }

    fn refusal_response(
        &self,
        error: ::aws_smithy_schema_server::ProtocolError,
        chosen: Option<::smithy_server_runtime::Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        self.inner.refusal_response(error, chosen, req)
    }

    fn wire_protocol(&self, req: &RtRequest) -> ::smithy_server_runtime::WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}
