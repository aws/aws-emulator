// SPDX-License-Identifier: CC0-1.0

//! How this service answers a request refused for a value outside a constraint its model
//! declares.
//!
//! # The rule
//!
//! Such a value never reaches a handler: the framework's own walk refuses the request
//! before one runs, and renders that refusal from the protocol's pre-dispatch envelope —
//! a body carrying the protocol's own discriminator and a lowercase sentence, which is not
//! what this service answers and which no service seam is handed. This layer answers it
//! instead, with the CLIENT-INPUT ERROR the addressed operation's own model declares (HTTP
//! 400), rendered in the envelope every failure of this service carries
//! ([`crate::scaffolded::Enveloped`]: the error shape's own `Message` and `Code`, the
//! exception's name in `Type`, and the response's own `RequestId`) through the codec the
//! request is served in — so the body, the media type and the `x-amzn-errortype` header are
//! the ones a handler-raised failure of this service already answers with.
//!
//! Which exception that is comes from the MODEL, not from this layer: an operation that
//! declares `ValidationException` names it, an operation that declares
//! `InvalidInputException` instead names that one ("the request was rejected because you
//! supplied an invalid or out-of-range value for an input parameter" is what its own
//! documentation says it reports), and an operation that declares neither states no
//! client-input error of its own, so its refusal is left to the framework
//! ([`refusal_of`]).
//!
//! The `Message` names the refused parameter and the requirement the model publishes for
//! it. These classes are stated:
//!
//! * a value outside a `@range`: the parameter, the value and the bound — the maximum
//!   stated bare, the minimum quoted;
//! * a collection outside a `@length` bound: the parameter, the SIZE the request carried and
//!   the bound the model declares (`Size '0' is less than minimum value: 1.`) — the size, not
//!   the value, because a collection's bound is about how much was sent and not about what;
//! * a STRING outside a `@length` bound: the parameter, the value the request carried and the
//!   longest (or shortest) value the member's published constraints describe — the repetition
//!   of a `@pattern` that anchors the whole value where the member declares one, and the
//!   `@length` bound otherwise ([`published_length_bounds`]);
//! * a value the QUERY STRING carried that the member's modelled number cannot hold: the
//!   parameter and the text the caller sent. Such a value never becomes a value at all, so
//!   no rule the model declares is ever judged and the framework's own codec diagnostic —
//!   which names a Rust type — is what a caller would otherwise read
//!   ([`unreadable_number`]);
//! * a value outside the providers a CSPM connector supports: an unsupported PROVIDER TYPE,
//!   listing the providers that are supported, each spelled as this model spells a cloud
//!   provider's name (`CloudProviderName`) rather than as the enum's own wire value, so the
//!   sentence lists what the model publishes and not a set written here;
//! * a member the operation's input declares `@required` that the request left out: the
//!   parameter alone, because there is no value to state — and only on the surface that
//!   states a sentence for it at all ([`Absent`]);
//! * the IDEMPOTENCY TOKEN an operation requires beyond the members its model marks
//!   `@required`, and every other check an operation states of its own
//!   ([`STATING_ITS_OWN_REQUEST_CHECKS`]): the same sentence an omitted parameter earns,
//!   stated ahead of anything this service's own state says about the call;
//! * a UNION member the request carried other than one member for ([`CHOOSING_BETWEEN`]):
//!   the parameter and the members it chooses between, read off the request's own document
//!   because such a document builds no input to read;
//! * a query parameter bound a value that is not the NUMBER its member targets: the
//!   parameter and the value the request carried ([`unreadable_number`]). That value is
//!   refused by the READ rather than by a constraint, so the walk below has no member to
//!   report it at — without this class the framework answers it with the codec's own
//!   diagnostic, under an error the operation does not model.
//!
//! Which VOCABULARY those sentences are stated in is the serving surface's own ([`Worded`]):
//! the cross-account INVITATION surface names a parameter in the lowerCamel spelling and
//! states neither the value nor the bound (`The request is rejected because the parameter
//! maxResults is out-of-bounds.`).
//!
//! One thing about the first sentence is a fact about the serving operation rather than
//! about the request: the CONNECTOR plane states the requirement without quoting the value
//! at all ("Value is greater than maximum value: …"), where every other operation quotes it
//! ("'101' is greater than maximum value: …") — the same value, refused in the same call,
//! is quoted by one operation and withheld by the next. So each operation carries the form
//! it states ([`Submitted`]) and the sentences themselves stay here, stated once.
//!
//! A second fact is the operation's too: which words an ABSENT required member is stated in.
//! The surface whose model declares `InvalidInputException` names the parameter the request
//! left out ("Missing required parameter: '…'."), where the surface whose model declares
//! `ValidationException` reports the same omission as one clause of the framework's counted
//! constraint envelope, as it reports every class but a value outside a `@range`
//! ([`Absent`]).
//!
//! A third fact is the operation's too: the EXPORT-JOB plane states no sentence of this
//! layer's at all. Its refusals are recorded in the framework's own counted constraint
//! envelope whatever class the request broke — a page size past its ceiling included — so
//! every refusal of that plane is left WHOLE to the framework
//! ([`STATING_THE_CONSTRAINT_ENVELOPE`], [`Stated`]).
//!
//! Every other constraint class keeps the framework's own wording: nothing records this
//! service's words for a value outside a `@pattern` or one outside any other enumerated
//! type's value set, so a
//! refusal carrying one is declined WHOLE rather than reported half in this service's voice
//! and half in the framework's. What a declined refusal is then stated with is the
//! framework's counted envelope with the two RENDERINGS AWS words differently from it — a
//! `@pattern` quoted without its whole-value anchors, and an enumerated type's value set
//! listed in the order the front door's own table of it is walked
//! ([`super::refusal_wording`]).
//!
//! # Where it is reached from
//!
//! [`Refusing`] is the wrapper every operation of this service is served behind
//! ([`super`]). It reads the violations through the shared collecting walk
//! ([`::service_common::validation`]) — the framework's own deserializer and constraint
//! walk — so this layer cannot refuse a request the walk behind it would admit, nor find a
//! different violation set from it.
//!
//! It is a wrapper of this crate's own rather than
//! [`::service_common::front_door::FrontDoor`] for one reason: that door exists to tell a
//! value the BODY carried from one the URI carried, a distinction this service does not
//! make (the model binds the same `MaxResults` to the query string on one operation and to
//! the body on another, and both are refused with the one sentence above), and its answers
//! are a table's `fn` pointers, which cannot carry the two per-operation facts above.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::constraints::{PatternTrait, Violation, ViolationKind};
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::{api_parameter_path, list_item_count, map_entry_count};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service,
};

use crate::ops::types::shared_types::{
    CLOUD_PROVIDER_NAME_VALUES, CSPM_CONNECTOR_PROVIDER_NAME_VALUES,
    SCHEMA_INVALID_INPUT_EXCEPTION, SCHEMA_VALIDATION_EXCEPTION,
};
use crate::ops::types::{InvalidInputException, ValidationException};

/// The status every client-input error of this model declares (`httpError 400`).
const CLIENT_INPUT_STATUS: u16 = 400;

/// How a sentence that states no value opens: the bare word where the quoted value would
/// have been (`Value is greater than maximum value: 100.`).
const WITHOUT_THE_VALUE: &str = "Value";

/// The member an operation that requires an idempotency token names, as this model spells
/// it.
///
/// The requirement itself is the operation's own check
/// ([`crate::ops::create_automation_rule_v2::refused_request`]); this is the name the
/// sentence it answers with states.
pub(crate) const IDEMPOTENCY_TOKEN_MEMBER: &str = "ClientToken";

/// The client-input error one operation names such a refusal with — the shape its own model
/// declares for a value it will not accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// `com.amazonaws.securityhub#ValidationException`, declared by the v2 surface and the
    /// connector plane.
    ValidationException,
    /// `com.amazonaws.securityhub#InvalidInputException`, declared by the CSPM surface.
    InvalidInputException,
}

impl Named {
    /// The wire error code: the shape's own name, which is what the `x-amzn-errortype`
    /// header, the body's discriminator and the envelope's `Type` all report.
    fn code(self) -> &'static str {
        match self {
            Self::ValidationException => "ValidationException",
            Self::InvalidInputException => "InvalidInputException",
        }
    }
}

/// Whether the sentence an operation states QUOTES the value the request carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Submitted {
    /// The sentence quotes the value the caller sent (`'101' is greater than …`).
    Quoted,
    /// The sentence names the requirement alone (`Value is greater than …`), whatever the
    /// caller sent.
    Withheld,
}

/// Which words an operation states a member its input declares `@required` and the request
/// left out in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Absent {
    /// The sentence naming the parameter the request left out
    /// (`Missing required parameter: 'Target'.`).
    NamedAsAParameter,
    /// One clause of the framework's counted constraint envelope, which is where the
    /// Smithy-validated surface records the omission (`Value null at '…' failed to satisfy
    /// constraint: Member must not be null`).
    TheConstraintEnvelope,
}

/// Which words an operation's refusal of a value outside a modelled constraint is stated
/// in: this service's own sentence, or the framework's counted constraint envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stated {
    /// The sentences this layer writes (`Invalid parameter '…'. …`).
    ItsOwnSentence,
    /// The counted constraint envelope the framework renders
    /// (`N validation error(s) detected: …`), which is what the EXPORT-JOB plane's own
    /// refusals are recorded in, whatever class the request broke
    /// ([`STATING_THE_CONSTRAINT_ENVELOPE`]).
    TheConstraintEnvelope,
}

/// The VOCABULARY the surface serving an operation states a refused parameter in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Worded {
    /// `Invalid parameter '<Member>'. …` — the parameter named as THIS model spells it,
    /// followed by the requirement the model publishes for it.
    NamingTheParameter,
    /// `The request is rejected because the parameter <member> …` — the parameter named in
    /// the lowerCamel spelling the cross-account membership surface states one in, and
    /// neither the value the request carried nor the bound it broke, because that surface
    /// states only WHICH parameter was refused and what was wrong with it.
    AsTheMembershipSurface,
}

/// The REQUEST CHECKS one operation states of its own, beyond the constraints its model
/// declares: the sentence it refuses a request with, read off that request through the codec
/// it is served in ([`STATING_ITS_OWN_REQUEST_CHECKS`]).
type OwnRequestChecks = fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<String>;

/// What one operation's refusal of a value outside a modelled constraint looks like: the
/// facts that are the operation's rather than the service's.
#[derive(Debug, Clone, Copy)]
pub struct Refusal {
    /// The client-input error the operation's own model declares, or `None` for an
    /// operation whose model declares none — whose refusal this layer leaves alone.
    named: Option<Named>,
    /// The form the operation's sentence states the refused value in.
    submitted: Submitted,
    /// Which words the operation states an absent required member in.
    absent: Absent,
    /// Which words the operation's refusal is stated in.
    stated: Stated,
    /// The vocabulary the surface serving the operation words a refused parameter in.
    worded: Worded,
    /// The request checks the operation states of its own.
    own_checks: Option<OwnRequestChecks>,
    /// The union member of the operation's input a refusal can be about, and the members it
    /// chooses between ([`CHOOSING_BETWEEN`]).
    choosing_between: Option<ChoosingBetween>,
}

/// The operations whose model declares `ValidationException`; every other operation of this
/// service declares `InvalidInputException`, bar the three in
/// [`DECLARING_NO_CLIENT_INPUT_ERROR`].
///
/// Read off the model (`smithy_query(query="operation", operation="…")` reports each
/// operation's `errors`), and held to it by
/// `every_operation_names_the_client_input_error_its_model_declares`, so an operation whose
/// error list changes fails there rather than silently naming a shape it does not declare.
const DECLARING_VALIDATION_EXCEPTION: &[&str] = &[
    "BatchUpdateFindingsV2",
    "CancelExportJobV2",
    "CreateAggregatorV2",
    "CreateAutomationRuleV2",
    "CreateConnector",
    "CreateConnectorV2",
    "CreateProviderDeployment",
    "CreateProviderTenant",
    "CreateTicketV2",
    "DeleteAggregatorV2",
    "DeleteAutomationRuleV2",
    "DeleteConnector",
    "DeleteConnectorV2",
    "DeleteProviderDeployment",
    "DeleteProviderTenant",
    "DescribeProductsV2",
    "DescribeSecurityHubV2",
    "DisableSecurityHubFeatureV2",
    "DisableSecurityHubV2",
    "EnableSecurityHubFeatureV2",
    "EnableSecurityHubV2",
    "GenerateRecommendedPolicyV2",
    "GetAggregatorV2",
    "GetAutomationRuleV2",
    "GetConnector",
    "GetConnectorV2",
    "GetExportJobV2",
    "GetFindingStatisticsV2",
    "GetFindingsTrendsV2",
    "GetFindingsV2",
    "GetProviderDeployment",
    "GetProviderTenant",
    "GetRecommendedPolicyV2",
    "GetRemediationsV2",
    "GetResourcesStatisticsV2",
    "GetResourcesTrendsV2",
    "GetResourcesV2",
    "GetSoftwareResourcesV2",
    "GetSoftwareStatisticsV2",
    "GetSoftwareV2",
    "ListAggregatorsV2",
    "ListAutomationRulesV2",
    "ListConnectors",
    "ListConnectorsV2",
    "ListExportJobsV2",
    "ListExposuresByRemediationV2",
    "ListFreeTrialStatusesV2",
    "ListProviderDeployments",
    "ListProviderTenants",
    "PutProviderParameters",
    "RegisterConnectorV2",
    "StartExportJobV2",
    "StartProviderDeployment",
    "UpdateAggregatorV2",
    "UpdateAutomationRuleV2",
    "UpdateConnector",
    "UpdateConnectorV2",
    "UpdateProviderDeployment",
    "UpdateProviderTenant",
    "UpdateSecurityHubV2",
];

/// The operations whose model declares NEITHER client-input error, so this layer states
/// nothing for them: a refusal that named a shape the operation does not declare would be
/// unmodelled to a client generated from this model.
const DECLARING_NO_CLIENT_INPUT_ERROR: &[&str] = &[
    "DisableSecurityHub",
    "EnableSecurityHub",
    "ListEnabledProductsForImport",
];

/// The CONNECTOR plane: the operations of the CSPM `Connector` and the `ConnectorV2`
/// resources, whose sentence withholds the value the request carried.
///
/// Stated as the whole plane rather than as the two list operations the recordings cover,
/// because the form belongs to the layer that serves these operations and not to one
/// member: every operation of the plane states its refusals the same way.
const WITHHOLDING_THE_SUBMITTED_VALUE: &[&str] = &[
    "CreateConnector",
    "CreateConnectorV2",
    "DeleteConnector",
    "DeleteConnectorV2",
    "GetConnector",
    "GetConnectorV2",
    "ListConnectors",
    "ListConnectorsV2",
    "RegisterConnectorV2",
    "UpdateConnector",
    "UpdateConnectorV2",
];

/// The EXPORT-JOB plane: the operations of the `ExportJobV2` resource, whose refusals are
/// recorded in the framework's own counted constraint envelope and not in the sentence the
/// rest of this service states for a parameter outside its bound — a page size past its
/// ceiling is reported there as one more constraint clause
/// (`Value '…' at 'maxResults' failed to satisfy constraint: Member must have value less
/// than or equal to …`).
///
/// Stated as the whole plane rather than as the one member the recordings cover, because the
/// words belong to the layer that serves these operations and not to a member: every
/// constraint class of every one of them is reported in that envelope.
const STATING_THE_CONSTRAINT_ENVELOPE: &[&str] = &[
    "CancelExportJobV2",
    "GetExportJobV2",
    "ListExportJobsV2",
    "StartExportJobV2",
];

/// The cross-account INVITATION plane: the operations of the `Invitation` resource, which
/// an account's administrator relationship is established through. Its refusals are worded
/// as the cross-account membership surface words one — the parameter named in the
/// framework's own lowerCamel spelling, in a sentence that states neither the value the
/// request carried nor the bound it broke.
///
/// Stated as the whole resource rather than as the one operation the recordings cover,
/// because the words belong to the surface that serves those operations and not to a member.
/// The member-administration operations beside them are NOT included: nothing records one of
/// theirs worded this way, and the page-size class of that surface is recorded in the
/// sentence the rest of this service states (`tests/all/parameter_range_refusals.rs`).
const WORDED_BY_THE_MEMBERSHIP_SURFACE: &[&str] = &[
    "AcceptAdministratorInvitation",
    "AcceptInvitation",
    "DeclineInvitations",
    "DeleteInvitations",
    "GetInvitationsCount",
    "InviteMembers",
    "ListInvitations",
];

/// The UNION members of an operation's input, with the members each chooses between.
///
/// A union IS one of its members: a document that carries none of them, or more than one, is
/// not a value of that union at all, so the codec builds no input from the request and the
/// constraint walk reports no violation — the request is then answered by whatever stands
/// behind this layer, which for a V2 operation is a report about the subscription rather than
/// about the request. This records what such a refusal NAMES, which the input's own schema
/// does not carry: a member schema whose target is a union carries that union's type but not
/// its member list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChoosingBetween {
    /// The input member that targets the union, as this model spells it.
    parameter: &'static str,
    /// The members that union declares, in the order the model declares them.
    members: &'static [&'static str],
}

/// The union members this layer states such a refusal for, by operation.
///
/// `every_union_choice_is_declared_by_its_operation` holds each entry to the MODEL — the
/// operation's input declares that member, its target is a union, and the union declares
/// those members. Every other union of this model keeps the framework's own wording, which
/// names the union too.
const CHOOSING_BETWEEN: &[(&str, ChoosingBetween)] = &[(
    "CreateAutomationRuleV2",
    ChoosingBetween {
        parameter: "Criteria",
        members: &["OcsfFindingCriteria", "ResourceCriteria"],
    },
)];

/// The operations that state REQUEST CHECKS of their own, beyond the constraints their model
/// declares: the answer each states for a request it refuses, read off that request through
/// the codec it is served in.
///
/// Such a check is the OPERATION's — it is about the members of one input, which only that
/// operation's own type names — and it is run HERE, in front of everything this service's
/// state says about the call, because that is the order the recordings show: a malformed
/// request is refused on its own terms rather than reported as a conflict with the
/// subscription the account does not hold (`super::authorization`).
///
/// `every_operation_stating_its_own_checks_declares_the_token` holds the entry that requires
/// an idempotency token to the model.
const STATING_ITS_OWN_REQUEST_CHECKS: &[(&str, OwnRequestChecks)] = &[(
    "CreateAutomationRuleV2",
    crate::ops::create_automation_rule_v2::refused_request,
)];

/// How `operation` refuses a value outside a modelled constraint.
///
/// Read once, where the operation is served, so a request pays no lookup.
#[must_use]
pub fn refusal_of(operation: &str) -> Refusal {
    let named = if DECLARING_NO_CLIENT_INPUT_ERROR.contains(&operation) {
        None
    } else if DECLARING_VALIDATION_EXCEPTION.contains(&operation) {
        Some(Named::ValidationException)
    } else {
        Some(Named::InvalidInputException)
    };
    let submitted = if WITHHOLDING_THE_SUBMITTED_VALUE.contains(&operation) {
        Submitted::Withheld
    } else {
        Submitted::Quoted
    };
    // Which words an absent required member is stated in follows the SAME split as the
    // client-input error above, and is read from it rather than from a second list: the
    // surface that declares `InvalidInputException` states a sentence about the one
    // parameter the request left out, and the Smithy-validated surface that declares
    // `ValidationException` records the omission in the framework's counted constraint
    // envelope, as it records every class but a value outside a `@range`.
    let absent = match named {
        Some(Named::InvalidInputException) => Absent::NamedAsAParameter,
        Some(Named::ValidationException) | None => Absent::TheConstraintEnvelope,
    };
    let stated = if STATING_THE_CONSTRAINT_ENVELOPE.contains(&operation) {
        Stated::TheConstraintEnvelope
    } else {
        Stated::ItsOwnSentence
    };
    let worded = if WORDED_BY_THE_MEMBERSHIP_SURFACE.contains(&operation) {
        Worded::AsTheMembershipSurface
    } else {
        Worded::NamingTheParameter
    };
    Refusal {
        named,
        submitted,
        absent,
        stated,
        worded,
        own_checks: STATING_ITS_OWN_REQUEST_CHECKS
            .iter()
            .find(|(named, _)| *named == operation)
            .map(|(_, checks)| *checks),
        choosing_between: CHOOSING_BETWEEN
            .iter()
            .find(|(named, _)| *named == operation)
            .map(|(_, choosing)| *choosing),
    }
}

/// One operation of this service, served behind its own refusal of a value outside a
/// modelled constraint.
///
/// A request that breaks nothing the layer states reaches what is behind it untouched, and
/// the modelled auth schemes stay that operation's own, so wrapping changes neither which
/// requests are served nor which schemes sign them.
///
/// `O` names the operation whose INPUT SCHEMA the collecting walk reads; `I` is what is
/// served once the layer admits the request, which is that same operation ([`Refusing::new`])
/// or another layer in front of it ([`Refusing::in_front_of`], how an operation whose absent
/// V2 subscription is reported as a CONFLICT is served: the input checks precede that report).
pub struct Refusing<O, I = O> {
    /// What is served once this layer admits the request.
    operation: I,
    /// How this operation refuses such a value ([`refusal_of`]).
    refusal: Refusal,
    /// The operation whose input schema the walk reads, which is a TYPE and not a value.
    schema: ::std::marker::PhantomData<fn() -> O>,
}

impl<O> Refusing<O, O> {
    /// Serve `operation` behind the refusal `refusal` describes.
    pub fn new(operation: O, refusal: Refusal) -> Self {
        Self::in_front_of(operation, refusal)
    }
}

impl<O, I> Refusing<O, I> {
    /// Serve `operation` — `O` itself, or another layer in front of it — behind the refusal
    /// `refusal` describes, reading `O`'s input schema for the violations.
    pub fn in_front_of(operation: I, refusal: Refusal) -> Self {
        Self {
            operation,
            refusal,
            schema: ::std::marker::PhantomData,
        }
    }
}

impl<O: Operation, I: ErasedOperation> ErasedOperation for Refusing<O, I> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The answer is computed in one call that reads, uses and drops the codec, before
        // the future is built: `&dyn ErasedServiceDefinition` is not `Sync`, so holding it
        // across an await would make this future non-`Send`. It is also what keeps this
        // layer a branch rather than one state machine per operation it serves
        // (`service_common::served_future`): a request it admits is served by the future
        // what stands behind it built.
        match self.answer(svc, req) {
            Some(response) => ::service_common::served_future::answered(response),
            None => self.operation.run(svc, req, ctx),
        }
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

impl<O: Operation, I> Refusing<O, I> {
    /// This layer's answer to `req`, or `None` when it breaks nothing the layer states — in
    /// which case the operation behind it is served, and a violation the layer declines is
    /// refused by the framework's own walk exactly as it was before.
    fn answer(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        // Everything this layer decides is ONE body for the whole service: what is compiled
        // per operation is the operation's own input SCHEMA and the collecting walk
        // instantiated for it, which is handed over as a function pointer
        // ([`refused_by_this_service`]). A binary linking this crate therefore carries one
        // copy of the deciding and one thin frame per operation, rather than a copy of the
        // deciding per operation.
        refused_by_this_service(
            self.refusal,
            served_protocol(svc, req),
            req,
            <O as Operation>::INPUT_SCHEMA,
            violations_of::<O>,
        )
    }
}

/// This layer's answer to `req`, decided from the refusal the serving operation states, the
/// operation's own input schema and the collecting walk instantiated for it — the three
/// things that are the operation's, handed over as data and a function pointer so this body
/// is compiled once rather than once per operation.
fn refused_by_this_service(
    refusal: Refusal,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    input_schema: &'static ::aws_smithy_schema::Schema,
    violations: ViolationsOf,
) -> Option<RtResponse> {
    // An operation whose refusals are the framework's counted constraint envelope states
    // nothing here whatever the request carries, so the walk is not run for it at all.
    if refusal.stated == Stated::TheConstraintEnvelope {
        return None;
    }
    // A value the codec cannot read as the NUMBER its member targets fails the READ rather
    // than a constraint, so the collecting walk has no member to report it at and the
    // operation behind this layer would fail the same read: it is stated here, before the
    // walk, which is also the order the request is read in.
    if let Some(message) = unreadable_number(input_schema, req, refusal) {
        return rendered(message, protocol, refusal);
    }
    if let Some(response) = answered(&violations(protocol, req), protocol, refusal, input_schema) {
        return Some(response);
    }
    // A union the request carried other than one member for leaves the codec no input to
    // build and the walk no member to report either, so it is read off the request's own
    // document.
    if let Some(message) = unchosen_union(refusal, req) {
        return rendered(message, protocol, refusal);
    }
    // The checks the operation states of its own, which AWS applies before it reports
    // anything about this service's own state ([`STATING_ITS_OWN_REQUEST_CHECKS`]).
    let message = refusal.own_checks.and_then(|checks| checks(protocol, req))?;
    rendered(message, protocol, refusal)
}

/// The collecting walk instantiated for ONE operation, as the function pointer this layer's
/// deciding body takes it by: the one thing about the walk that is per operation is the
/// input it reads, so the walk travels as a pointer rather than as a type parameter of
/// everything that asks it.
type ViolationsOf = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<(Violation, SubmittedEcho)>;

/// The codec the request is SERVED in: the author's `override_protocol` when the service
/// replaces the model-derived one, else the one the definition selects FOR THIS REQUEST.
///
/// The ONE resolution every layer of this service reads a request through, so two of them
/// cannot read one request with two codecs.
fn served_protocol<'s>(svc: &'s dyn Service, req: &RtRequest) -> &'s dyn ServerHttpProtocol {
    svc.override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol())
}

/// Every violation that refuses `req` before `O`'s handler runs, each with the value a clause
/// can state it by.
///
/// The ONE call into the shared collecting walk, so every reader of this layer — the words
/// below and the question [`breaks_a_modelled_constraint`] answers — asks the same walk, with
/// one instantiation of it compiled per operation rather than one per reader.
fn violations_of<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    ::service_common::validation::refusing_violations_with_echoes::<O>(protocol, req)
}

/// Whether `req` carries a value outside a constraint `O`'s own input declares.
///
/// The question the BOUNDARY answers before anything this service's state says: the modelled
/// constraints of a request are checked where the request is read, so an ADMITTED operation's
/// report about this service's own state is reached only by a request the model admits
/// ([`super::authorization`] asks this before it reads the store, for the classes this layer
/// leaves to the framework's own wording — which the framework refuses inside the operation's
/// own walk, behind that report).
///
/// Read through [`violations_of`], the same call the words below are built from, so a request
/// this answers `true` for is exactly a request the boundary refuses, whichever layer words
/// it — and so the walk is compiled once per operation rather than once per reader.
#[must_use]
pub fn breaks_a_modelled_constraint<O: Operation>(svc: &dyn Service, req: &RtRequest) -> bool {
    let protocol = served_protocol(svc, req);
    !violations_of::<O>(protocol, req).is_empty()
}

/// This service's answer to `refused`, serialized through `protocol`: the operation's own
/// client-input error in the envelope every failure of this service carries.
///
/// `None` when this layer states nothing about the violations it was handed, which leaves
/// them to the framework's own wording.
fn answered(
    refused: &[(Violation, SubmittedEcho)],
    protocol: &dyn ServerHttpProtocol,
    refusal: Refusal,
    schema: &Schema,
) -> Option<RtResponse> {
    // An operation whose refusals are recorded in the framework's counted constraint
    // envelope states no sentence of this layer's, whatever class the request broke: the
    // refusal is left WHOLE to the framework, which words it.
    if refusal.stated == Stated::TheConstraintEnvelope {
        return None;
    }
    rendered(stated(refused, refusal, schema)?, protocol, refusal)
}

/// `message` as this service answers it: the operation's own client-input error in the
/// envelope every failure of this service carries, serialized through `protocol`.
///
/// The ONE rendering of a refusal this layer states, so the class of the refusal decides the
/// sentence and nothing else about the answer.
fn rendered(
    message: String,
    protocol: &dyn ServerHttpProtocol,
    refusal: Refusal,
) -> Option<RtResponse> {
    let named = refusal.named?;
    // A shape the codec could not write at all leaves the request to the layers behind this
    // one, which refuse it in the framework's own envelope: a 400 that dropped the
    // diagnosis would be worse than one worded by another layer. Nothing reaches here but
    // these two modelled shapes, whose members are two strings, so the arm is unreachable
    // for a well-formed codec rather than a failure this layer swallows.
    let rendered = match named {
        Named::ValidationException => protocol.serialize_error(
            &crate::scaffolded::Enveloped::new(
                &ValidationException {
                    message: Some(message),
                    // The shape declares `Code` beside `Message`, and this service fills it
                    // with the exception's own name, as every other failure of it does.
                    code: Some(named.code().to_string()),
                },
                named.code(),
            ),
            &SCHEMA_VALIDATION_EXCEPTION,
            named.code(),
            CLIENT_INPUT_STATUS,
        ),
        Named::InvalidInputException => protocol.serialize_error(
            &crate::scaffolded::Enveloped::new(
                &InvalidInputException {
                    message: Some(message),
                    code: Some(named.code().to_string()),
                },
                named.code(),
            ),
            &SCHEMA_INVALID_INPUT_EXCEPTION,
            named.code(),
            CLIENT_INPUT_STATUS,
        ),
    };
    rendered.ok()
}

/// The sentence a request that bound a query parameter a value that is NOT the number the
/// member targets earns, or `None` when every number the request bound converts.
///
/// Such a value is refused by the READ rather than by a constraint: the codec builds no
/// input from it, so the collecting walk has no member to report a violation at and the
/// framework answers it with the codec's own diagnostic under an error the operation does
/// not model. The sentence states the parameter and the value the request carried, which is
/// how this service states a parameter it will not accept.
///
/// WHICH members such a refusal can be about, and WHETHER a value converts, are not this
/// service's to decide: both come from the shared reading
/// ([`::service_common::query_value_coercion`]), which is held to the framework's own
/// query-value reader — the reader this layer stands in front of — and parses at the
/// MODELLED width, so a page size one past the largest `Integer` is refused here rather than
/// left to that reader. Only the SENTENCE is this service's.
///
/// Stated for a NUMBER alone: the shared reading also converts a boolean, and nothing
/// records what this service says about a boolean it cannot read, so such a refusal keeps
/// the framework's wording. And stated only by an operation that QUOTES the value a request
/// carried, for the same reason: the operations that withhold it state the requirement
/// alone, and nothing records what they state for a value that is not a number.
fn unreadable_number(schema: &'static Schema, req: &RtRequest, refusal: Refusal) -> Option<String> {
    if refusal.submitted != Submitted::Quoted {
        return None;
    }
    let query = ::service_common::request_query(req.uri())?;
    ::service_common::query_value_coercion::coercible_query_members(schema)
        .filter(|(_, target)| is_a_number(*target))
        .find_map(|(bound_as, target)| {
            // The value is read off the request line the way the protocol's own query
            // deserializer binds one, so this layer and the read it stands in front of
            // cannot disagree about what the request bound.
            let value = ::service_common::bound_query_parameter(query, bound_as)?;
            (!::service_common::query_value_coercion::converts(&value, target)).then(|| {
                match refusal.worded {
                    // The article before the value is the service's own fixed text, not
                    // grammar this layer computes: the recorded refusal of a page size that
                    // is not a number states `Expected a number, value was a <value>.`, with
                    // the parameter and the value taken from the request.
                    Worded::NamingTheParameter => format!(
                        "Invalid parameter '{}'. Expected a number, value was a {value}.",
                        parameter(bound_as)
                    ),
                    // The membership surface states WHICH parameter it would not read and
                    // nothing of the value, as it states every other parameter it refuses.
                    Worded::AsTheMembershipSurface => format!(
                        "The request is rejected because the parameter {} has an invalid \
                         value.",
                        uncapitalised(bound_as)
                    ),
                }
            })
        })
}

/// Whether `target` is one of the NUMBER types a query value is converted into — the targets
/// this service's "expected a number" sentence is about. Every other target the shared
/// reading converts (a boolean) keeps the framework's wording.
fn is_a_number(target: ShapeType) -> bool {
    matches!(
        target,
        ShapeType::Byte
            | ShapeType::Short
            | ShapeType::Integer
            | ShapeType::Long
            | ShapeType::Float
            | ShapeType::Double
    )
}

/// The sentence `refused` earns, or `None` when this layer states nothing about it.
///
/// `None` when there is nothing to refuse, and when ANY violation carries a class this
/// layer has no sentence for — the whole refusal, because a caller must not read one
/// finding in this service's words and the next in the framework's. The sentence is about
/// ONE value, so the first finding is the one stated, as the walk found it.
///
/// A violation the walk reported TWICE about one value is stated once: a string outside its
/// member's `@length` bound is also outside a `@pattern` that bounds the whole value's
/// length, and those two findings are one thing about one member
/// ([`folded_into_a_length_clause`]).
fn stated(
    refused: &[(Violation, SubmittedEcho)],
    refusal: Refusal,
    schema: &Schema,
) -> Option<String> {
    let stated: Option<Vec<String>> = refused
        .iter()
        .filter(|(violation, _)| !folded_into_a_length_clause(violation, refused))
        .map(|(violation, echo)| clause(violation, echo, refusal, schema))
        .collect();
    stated?.into_iter().next()
}

/// Whether `violation` is the `@pattern` finding a LENGTH clause about the same member
/// already states.
///
/// A `@pattern` that anchors the whole value and bounds its repetition
/// ([`pattern_length_bounds`]) states a LENGTH requirement: a value too long for the
/// member's `@length` bound is too long for that pattern as well, and the walk reports both.
/// They are one refusal of one member, so the length clause states it and this one is folded
/// into it — rather than declining the whole refusal for a class this layer has no words for.
fn folded_into_a_length_clause(
    violation: &Violation,
    refused: &[(Violation, SubmittedEcho)],
) -> bool {
    let ViolationKind::Pattern(pattern) = &violation.kind else {
        return false;
    };
    pattern_length_bounds(pattern).is_some()
        && refused.iter().any(|(other, _)| {
            other.path == violation.path
                && matches!(
                    other.kind,
                    ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
                )
        })
}

/// What this service says about one refused value, or `None` for a class it states nothing
/// about.
///
/// One sentence per class, so the wording of a finding cannot differ with which member
/// raised it; the operation's own facts ([`Refusal`]) decide only the VOCABULARY it is
/// stated in, whether the half that names the value names it, and whether an omitted
/// parameter is named here at all.
fn clause(
    violation: &Violation,
    echo: &SubmittedEcho,
    refusal: Refusal,
    schema: &Schema,
) -> Option<String> {
    match &violation.kind {
        // A member the input declares `@required` that the request left out: the sentence
        // names the parameter and nothing else, because the request carried no value for it
        // to state. Only the surface that states such a sentence at all states it; the other
        // leaves the omission to the framework's counted envelope.
        ViolationKind::MissingRequiredMember if refusal.absent == Absent::NamedAsAParameter => {
            Some(missing_parameter(&parameter(&violation.path)))
        }
        _ => match refusal.worded {
            Worded::NamingTheParameter => naming_the_parameter(violation, echo, refusal, schema),
            Worded::AsTheMembershipSurface => as_the_membership_surface(violation),
        },
    }
}

/// The sentence the surface that names a parameter as this model spells it states about one
/// refused value, or `None` for a class it states nothing about.
fn naming_the_parameter(
    violation: &Violation,
    echo: &SubmittedEcho,
    refusal: Refusal,
    schema: &Schema,
) -> Option<String> {
    let submitted = refusal.submitted;
    match &violation.kind {
        ViolationKind::MaxValue(maximum) => Some(format!(
            "Invalid parameter '{}'. {} is greater than maximum value: {maximum}.",
            parameter(&violation.path),
            stated_value(violation, echo, submitted)?
        )),
        ViolationKind::MinValue(minimum) => Some(format!(
            "Invalid parameter '{}'. {} is less than minimum value: '{minimum}'.",
            parameter(&violation.path),
            stated_value(violation, echo, submitted)?
        )),
        // A value outside a `@length` bound is refused in the terms that bound is ABOUT. A
        // COLLECTION's bound is about its SIZE, so the sentence states the size the request
        // carried and the bound the model declares, and no value at all — the size is the
        // value's, whatever the value was.
        ViolationKind::MinLength(minimum) if collection_size(violation).is_some() => Some(format!(
            "Invalid parameter '{}'. Size '{}' is less than minimum value: {minimum}.",
            parameter(&violation.path),
            collection_size(violation)?
        )),
        ViolationKind::MaxLength(maximum) if collection_size(violation).is_some() => Some(format!(
            "Invalid parameter '{}'. Size '{}' is greater than maximum value: {maximum}.",
            parameter(&violation.path),
            collection_size(violation)?
        )),
        // A STRING's bound is about its LENGTH, so the sentence states the value the request
        // carried and the longest (or shortest) value the member admits — the bound its own
        // published constraints describe ([`published_length_bounds`]).
        ViolationKind::MinLength(minimum) => Some(format!(
            "Invalid parameter '{}'. {} is shorter than minimum length: '{}'.",
            parameter(&violation.path),
            stated_value(violation, echo, submitted)?,
            published_length_bounds(&violation.path, schema).map_or(*minimum, |(min, _)| min)
        )),
        ViolationKind::MaxLength(maximum) => Some(format!(
            "Invalid parameter '{}'. {} is longer than maximum length: '{}'.",
            parameter(&violation.path),
            stated_value(violation, echo, submitted)?,
            published_length_bounds(&violation.path, schema).map_or(*maximum, |(_, max)| max)
        )),
        // A value outside the providers a CSPM connector supports: the refusal is about the
        // PROVIDER TYPE rather than about a member's value set, so it names neither the
        // member nor the value — only the providers that are supported.
        ViolationKind::EnumValue(values) if is_the_cspm_provider_set(values) => {
            Some(unsupported_cspm_provider())
        }
        // Nothing records this service's words for a value outside a `@pattern` or one
        // outside any other enumerated type's value set, so such a refusal keeps the
        // framework's wording rather than being given a sentence this API has not been
        // observed to state.
        _ => None,
    }
}

/// The sentence the cross-account membership surface states about one refused value, or
/// `None` for a class it states nothing about.
///
/// It names the parameter alone, in the spelling that surface states one in, and neither the
/// value nor the bound: a caller is told WHICH parameter was refused and what was wrong with
/// it, and reads the requirement off the model.
fn as_the_membership_surface(violation: &Violation) -> Option<String> {
    match &violation.kind {
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_) => Some(format!(
            "The request is rejected because the parameter {} is out-of-bounds.",
            membership_parameter(&violation.path)
        )),
        _ => None,
    }
}

/// The sentence every surface of this service states for a parameter the request left out.
pub(crate) fn missing_parameter(parameter: &str) -> String {
    format!("Missing required parameter: '{parameter}'.")
}

/// The SIZE a `@length` clause about a COLLECTION states: how many elements or entries the
/// request carried, as the framework's own rendering of a collection states it (`0 items`,
/// `2 entries`), read through the shared reading of those renderings so no two services
/// disagree about how much one collection held.
///
/// `None` for a violation whose value is not one of those summaries, which is how a STRING's
/// own `@length` violation is told from a collection's: a string renders as itself.
fn collection_size(violation: &Violation) -> Option<usize> {
    let stored = violation.value.as_deref()?;
    list_item_count(stored).or_else(|| map_entry_count(stored))
}

/// The LENGTH bounds the member at `path` publishes beyond its `@length` trait: the
/// repetition of a `@pattern` that anchors the whole value, read off that member's own
/// schema.
///
/// Such a member publishes its length twice — `@length` and the pattern's own `{min,max}` —
/// and what a caller is told is the longest value the member ADMITS, which is the one the
/// pattern states. Read off the SCHEMA rather than off whichever findings the walk reported,
/// so one member states one bound whatever value was sent. `None` for a member that declares
/// no such pattern, whose `@length` bound is the whole of what it publishes, and for a member
/// nested below the input's own, whose schema this reading does not descend to.
fn published_length_bounds(path: &str, schema: &Schema) -> Option<(i64, i64)> {
    let member = schema.members().iter().find(|member| {
        member
            .member_name()
            .is_some_and(|name| ::aws_smithy_schema_server::constraints::path::member(name) == path)
    })?;
    let declared = member.traits()?.get(&PatternTrait::TRAIT_ID)?;
    pattern_length_bounds(declared.as_any().downcast_ref::<PatternTrait>()?.regex)
}

/// The length bounds a `@pattern` publishes: the repetition an expression that anchors the
/// WHOLE value and repeats ONE character class closes with (`^[\x21-\x7E]{1,64}$` admits 1 to
/// 64 characters), or `None` for every other expression.
///
/// The repetition is read as a length only where it governs a single character — a class
/// (`[…]`), a `.`, or one escaped or literal character — because the count a repetition of a
/// GROUP states is a count of groups rather than of characters (`^(ab){1,64}$` admits 128),
/// and a bound stated from one would be a length the member does not publish.
fn pattern_length_bounds(pattern: &str) -> Option<(i64, i64)> {
    let body = pattern.strip_prefix('^')?.strip_suffix('$')?;
    let (repeated, repetition) = body.rsplit_once('{')?;
    if !repeats_one_character(repeated) {
        return None;
    }
    let (minimum, maximum) = repetition.strip_suffix('}')?.split_once(',')?;
    Some((minimum.trim().parse().ok()?, maximum.trim().parse().ok()?))
}

/// Whether `repeated` is an expression whose repetition counts CHARACTERS: one character
/// class, one `.`, or one escaped or literal character, and nothing before it.
fn repeats_one_character(repeated: &str) -> bool {
    if let Some(inside) = repeated
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        // A `]` inside the class would have closed it early, leaving the rest of `repeated`
        // outside the class — so what is repeated would be more than one character.
        return !inside.contains(']');
    }
    let characters: Vec<char> = repeated.chars().collect();
    match characters.as_slice() {
        ['\\', _] => true,
        [only] => !matches!(only, ')' | ']'),
        _ => false,
    }
}

/// How a clause names the value it is about: the value the caller submitted, quoted, where
/// the operation states it, and the bare word the sentence opens with where it does not.
///
/// A value the model marks `@sensitive` is never quoted, whichever form the operation
/// states: the service does not disclose such a value, and the requirement — the parameter
/// and its bound — is what a caller needs to fix the request.
///
/// `None` for a submitted value this walk renders no text for, where the sentence would
/// quote one: a clause states the value the caller sent or no value at all, never text
/// nobody sent.
fn stated_value(violation: &Violation, echo: &SubmittedEcho, submitted: Submitted) -> Option<String> {
    if violation.sensitive {
        return Some(WITHOUT_THE_VALUE.to_string());
    }
    match submitted {
        Submitted::Quoted => match echo {
            SubmittedEcho::Rendered(value) => Some(format!("'{value}'")),
            SubmittedEcho::Absent | SubmittedEcho::Unrendered => None,
        },
        Submitted::Withheld => Some(WITHOUT_THE_VALUE.to_string()),
    }
}

/// Whether `values` is the value set `CspmConnectorProviderName` declares — the providers a
/// CSPM connector supports.
///
/// Recognised by the SET rather than by a member name, so every member of the model that
/// targets that enum is refused alike and a member added to the model needs nothing here.
fn is_the_cspm_provider_set(values: &[String]) -> bool {
    values.len() == CSPM_CONNECTOR_PROVIDER_NAME_VALUES.len()
        && values
            .iter()
            .zip(CSPM_CONNECTOR_PROVIDER_NAME_VALUES)
            .all(|(value, declared)| value == declared)
}

/// The sentence this service refuses a provider a CSPM connector does not support with.
///
/// Fixed text but for the supported providers, which come from the model
/// ([`supported_cspm_providers`]): the refused value is not named, because the requirement
/// is the set of providers and not the one value outside it.
fn unsupported_cspm_provider() -> String {
    format!(
        "Unsupported CSPM provider type. Supported types are: {}",
        supported_cspm_providers()
    )
}

/// The providers a CSPM connector supports, as that sentence lists them: each value
/// `CspmConnectorProviderName` declares, spelled as this model spells a cloud provider's
/// name, in the order the enum declares them, closed by `and`.
fn supported_cspm_providers() -> String {
    let named: Vec<&str> = CSPM_CONNECTOR_PROVIDER_NAME_VALUES
        .iter()
        .map(|provider| cloud_provider_name(provider))
        .collect();
    match named.split_last() {
        Some((last, [])) => (*last).to_string(),
        Some((last, leading)) => format!("{} and {last}", leading.join(", ")),
        None => String::new(),
    }
}

/// `provider` as this model spells a cloud provider's NAME: the `CloudProviderName` value
/// that names the same provider (`AZURE` -> `Azure`), which is how a sentence about a
/// provider names it, and the enum's own value where the model declares no such name.
fn cloud_provider_name(provider: &'static str) -> &'static str {
    CLOUD_PROVIDER_NAME_VALUES
        .iter()
        .copied()
        .find(|named| named.eq_ignore_ascii_case(provider))
        .unwrap_or(provider)
}

/// The parameter a violation is about, as THIS model spells it.
///
/// The framework's walk spells a member path lowerCamel, because that casing is a
/// convention of its own envelope rather than a fact of a model; every member this model
/// declares begins with a capital (`every_modelled_member_is_declared_capitalised` holds
/// the model to it), so the API spelling is recovered by restoring that capital on each
/// segment. The step the walk takes from a collection into one of its elements is not a
/// parameter of any API, so it is folded first
/// ([`api_parameter_path`](::service_common::validation_message::api_parameter_path)).
fn parameter(path: &str) -> String {
    api_parameter_path(path)
        .split('.')
        .map(capitalised)
        .collect::<Vec<String>>()
        .join(".")
}

/// `segment` with its first character upper-cased, and the rest exactly as it was.
fn capitalised(segment: &str) -> String {
    let mut characters = segment.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The parameter a violation is about, as the cross-account membership surface spells one:
/// the lowerCamel spelling, which is the path the framework's walk already reports, with the
/// collection step folded away as [`parameter`] folds it.
fn membership_parameter(path: &str) -> String {
    api_parameter_path(path)
}

/// `segment` with its first character lower-cased, and the rest exactly as it was — the
/// lowerCamel spelling of a member this model declares capitalised.
fn uncapitalised(segment: &str) -> String {
    let mut characters = segment.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The sentence a UNION the request carried other than exactly one member for earns, or
/// `None` for a request that chose exactly one — and for every operation whose unions this
/// layer states nothing about ([`CHOOSING_BETWEEN`]).
///
/// Read off the request's own DOCUMENT rather than through the codec, because there is no
/// value to read: a document carrying none of the union's members, or more than one, is not a
/// value of that union, so the codec builds no input and the walk reports no violation. This
/// service declares one protocol (restJson1), whose document is the request body and which
/// expresses a union as an object carrying the one member it chose.
fn unchosen_union(refusal: Refusal, req: &RtRequest) -> Option<String> {
    let choosing = refusal.choosing_between?;
    let document: ::serde_json::Value = ::serde_json::from_slice(req.body().bytes()?).ok()?;
    let carried = document.get(choosing.parameter)?;
    let chosen = carried.as_object().map_or(0, |members| {
        members
            .keys()
            .filter(|member| choosing.members.contains(&member.as_str()))
            .count()
    });
    (chosen != 1).then(|| {
        format!(
            "{} must specify exactly one of {}",
            choosing.parameter,
            one_of(choosing.members)
        )
    })
}

/// The members a sentence lists a union's choice between: each name, in the order the model
/// declares them, closed by `or`.
fn one_of(members: &[&str]) -> String {
    match members.split_last() {
        Some((last, [])) => (*last).to_string(),
        Some((last, leading)) => format!("{} or {last}", leading.join(", ")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model that generated this crate, beside it.
    const MODEL_PATH: &str = "smithy-model/com-amazonaws-securityhub-securityhubapiservice.json";

    /// The input schema the rows below read a member's own published constraints off — the
    /// operation whose input declares `ClientToken`, `Actions`, `Criteria` and `Tags`. A
    /// violation naming a member this input does not declare reads no pattern, which is the
    /// fallback every other operation's members take here.
    const CREATING_A_RULE: &Schema = crate::ops::types::CREATE_AUTOMATION_RULE_V2_INPUT_SCHEMA;

    /// [`stated`] over that schema, which is what the serving layer hands it for the
    /// operation addressed.
    fn stated_for(refused: &[(Violation, SubmittedEcho)], refusal: Refusal) -> Option<String> {
        stated(refused, refusal, CREATING_A_RULE)
    }

    /// One violation of `kind` at `path`, as the collecting walk hands this layer one,
    /// carrying the value the caller submitted.
    fn violation(path: &str, kind: ViolationKind, submitted: &str) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: Some(submitted.to_string()),
                sensitive: false,
            },
            SubmittedEcho::Rendered(submitted.to_string()),
        )
    }

    /// One violation of a member the request left out, as the collecting walk hands this
    /// layer one: there is no value, so the echo renders none.
    fn absent(path: &str) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind: ViolationKind::MissingRequiredMember,
                value: None,
                sensitive: false,
            },
            SubmittedEcho::Absent,
        )
    }

    /// One violation of `kind` on a COLLECTION of `counted` elements or entries, as the
    /// collecting walk hands this layer one: the framework's own rendering of a collection is
    /// that count, and the echo is the collection itself — whose text is a different length
    /// from the count, so a clause stating the size can only have read the count.
    fn collection(
        path: &str,
        kind: ViolationKind,
        counted: usize,
        of: &str,
    ) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: Some(format!("{counted} {of}")),
                sensitive: false,
            },
            SubmittedEcho::Rendered(format!("[{}]", vec!["element"; counted].join(", "))),
        )
    }

    /// The refusal of an operation that states a sentence of this layer's: the form
    /// `submitted` names the refused value in, on the surface that names a parameter the
    /// request left out.
    fn refusing(submitted: Submitted) -> Refusal {
        Refusal {
            named: Some(Named::InvalidInputException),
            submitted,
            absent: Absent::NamedAsAParameter,
            stated: Stated::ItsOwnSentence,
            worded: Worded::NamingTheParameter,
            own_checks: None,
            choosing_between: None,
        }
    }

    /// The same refusal on the cross-account membership surface, which words a refused
    /// parameter in its own vocabulary.
    fn worded_by_the_membership_surface(submitted: Submitted) -> Refusal {
        Refusal {
            worded: Worded::AsTheMembershipSurface,
            ..refusing(submitted)
        }
    }

    /// The same refusal on the surface that records an omitted parameter in the framework's
    /// counted constraint envelope instead of naming it in a sentence.
    fn recording_an_omission_in_the_envelope(submitted: Submitted) -> Refusal {
        Refusal {
            named: Some(Named::ValidationException),
            absent: Absent::TheConstraintEnvelope,
            ..refusing(submitted)
        }
    }

    /// One row of a clause table: the case, the violations one request broke, and the
    /// message the refusal states.
    type ClauseRow = (
        &'static str,
        Vec<(Violation, SubmittedEcho)>,
        &'static str,
    );

    /// One row of a clause table whose sentence differs with the form the addressed
    /// operation states a value in: the case, the violations, the sentence that quotes the
    /// value and the sentence that withholds it.
    type QuotedAndWithheldRow = (
        &'static str,
        Vec<(Violation, SubmittedEcho)>,
        &'static str,
        &'static str,
    );

    /// One row of the range table: the case, the violations one request broke, the form the
    /// addressed operation states its value in, and the message the refusal states.
    type Row = (
        &'static str,
        Vec<(Violation, SubmittedEcho)>,
        Submitted,
        &'static str,
    );

    /// RULE: a value outside its member's `@range` is refused with the sentence naming the
    /// parameter and the bound the model declares — quoting the value the request carried,
    /// or naming the requirement alone where the addressed operation states it that way.
    ///
    /// The rows differ along what the rule generalises over: which half of the range was
    /// broken, which of the two sentence forms the operation states, which member and which
    /// bound, how far outside the bound the value fell, how many findings one request
    /// carries, and the depth of the member the violation names.
    #[test]
    fn a_value_outside_its_range_is_refused_naming_the_parameter_and_the_bound() {
        // (case, the violations one request broke, the form, the message)
        let rows: Vec<Row> = vec![
            (
                "a page size one past its ceiling",
                vec![violation("maxResults", ViolationKind::MaxValue("100".into()), "101")],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100.",
            ),
            (
                "a page size far past its ceiling",
                vec![violation(
                    "maxResults",
                    ViolationKind::MaxValue("100".into()),
                    "2147483647",
                )],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '2147483647' is greater than maximum value: 100.",
            ),
            (
                "the same ceiling on an operation that withholds the value",
                vec![violation("maxResults", ViolationKind::MaxValue("100".into()), "101")],
                Submitted::Withheld,
                "Invalid parameter 'MaxResults'. Value is greater than maximum value: 100.",
            ),
            (
                "a page size at zero, below its floor",
                vec![violation("maxResults", ViolationKind::MinValue("1".into()), "0")],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'.",
            ),
            (
                "a negative page size, below its floor",
                vec![violation("maxResults", ViolationKind::MinValue("1".into()), "-1")],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '-1' is less than minimum value: '1'.",
            ),
            (
                "the same floor on an operation that withholds the value",
                vec![violation("maxResults", ViolationKind::MinValue("1".into()), "0")],
                Submitted::Withheld,
                "Invalid parameter 'MaxResults'. Value is less than minimum value: '1'.",
            ),
            (
                "another member, with another ceiling",
                vec![violation(
                    "updateStatus",
                    ViolationKind::MaxValue("10".into()),
                    "11",
                )],
                Submitted::Quoted,
                "Invalid parameter 'UpdateStatus'. '11' is greater than maximum value: 10.",
            ),
            (
                "a member nested inside a submitted structure",
                vec![violation(
                    "sortCriteria.ruleOrder",
                    ViolationKind::MinValue("1".into()),
                    "0",
                )],
                Submitted::Quoted,
                "Invalid parameter 'SortCriteria.RuleOrder'. '0' is less than minimum \
                 value: '1'.",
            ),
            (
                "an element of a submitted list",
                vec![violation(
                    "severities.1.member",
                    ViolationKind::MaxValue("99".into()),
                    "100",
                )],
                Submitted::Quoted,
                "Invalid parameter 'Severities[0]'. '100' is greater than maximum value: 99.",
            ),
            (
                "two findings at once: the first is the one stated",
                vec![
                    violation("maxResults", ViolationKind::MaxValue("100".into()), "101"),
                    violation("ruleOrder", ViolationKind::MinValue("1".into()), "0"),
                ],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100.",
            ),
        ];

        for (case, refused, submitted, message) in rows {
            let actual = stated_for(&refused, refusing(submitted));
            assert_eq!(
                actual.as_deref(),
                Some(message),
                "case {case:?}: expected the parameter refusal {message:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a value outside the providers a CSPM connector supports is refused as an
    /// unsupported provider TYPE, listing the providers the model publishes — the same
    /// sentence whatever the caller sent, whichever member carried it and whichever form
    /// the addressed operation states a value in.
    ///
    /// The rows differ along what the rule generalises over: a value from another of this
    /// service's provider enums, one differing only in case, one no enum declares, the
    /// member that carried it, and both sentence forms.
    #[test]
    fn an_unsupported_cspm_provider_is_refused_naming_the_providers_the_model_publishes() {
        // The supported set comes from the model's own enums, so the sentence is checked
        // against what `CspmConnectorProviderName` and `CloudProviderName` declare.
        let expected = "Unsupported CSPM provider type. Supported types are: Azure and GCP";
        let cspm_providers: Vec<String> = CSPM_CONNECTOR_PROVIDER_NAME_VALUES
            .iter()
            .map(|provider| (*provider).to_string())
            .collect();

        for (case, path, submitted, sent) in [
            (
                "a provider of the connector-v2 enum",
                "providerName",
                Submitted::Quoted,
                "JIRA_CLOUD",
            ),
            (
                "a supported provider in the wrong case",
                "providerName",
                Submitted::Quoted,
                "azure",
            ),
            (
                "a provider no enum of this service declares",
                "providerName",
                Submitted::Quoted,
                "OracleCloud",
            ),
            (
                "the form that withholds a value states the same sentence",
                "providerName",
                Submitted::Withheld,
                "JIRA_CLOUD",
            ),
            (
                "a member of another name targeting the same enum",
                "provider.name",
                Submitted::Quoted,
                "AWS",
            ),
        ] {
            let refused = vec![violation(
                path,
                ViolationKind::EnumValue(cspm_providers.clone()),
                sent,
            )];
            let actual = stated_for(&refused, refusing(submitted));
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                !actual.unwrap_or_default().contains(sent),
                "case {case:?}: the sentence names the supported providers and not the \
                 refused value"
            );
        }
    }

    /// Every other constraint class keeps the framework's wording — and so does a request
    /// that broke one this layer words AND one it does not, which is left whole.
    #[test]
    fn every_other_class_is_declined() {
        let rows: Vec<(&str, Vec<(Violation, SubmittedEcho)>)> = vec![
            ("no violation at all", vec![]),
            (
                "a value outside a @pattern",
                vec![violation(
                    "regionLinkingMode",
                    ViolationKind::Pattern("\\S".into()),
                    " ",
                )],
            ),
            (
                "a value outside another enumerated type's value set",
                vec![violation(
                    "providers",
                    ViolationKind::EnumValue(vec![
                        "AWS".to_string(),
                        "Azure".to_string(),
                        "GCP".to_string(),
                    ]),
                    "OracleCloud",
                )],
            ),
            (
                "one class this layer words beside one it does not",
                vec![
                    violation("maxResults", ViolationKind::MaxValue("100".into()), "101"),
                    violation(
                        "regionLinkingMode",
                        ViolationKind::Pattern("\\S".into()),
                        " ",
                    ),
                ],
            ),
            (
                "an absent required member beside a class this layer does not word",
                vec![
                    absent("target"),
                    violation(
                        "regionLinkingMode",
                        ViolationKind::Pattern("\\S".into()),
                        " ",
                    ),
                ],
            ),
        ];

        for (case, refused) in rows {
            for submitted in [Submitted::Quoted, Submitted::Withheld] {
                let actual = stated_for(&refused, refusing(submitted));
                assert!(
                    actual.is_none(),
                    "case {case:?} ({submitted:?}): expected this layer to decline the \
                     refusal, got {actual:?}"
                );
            }
        }
    }

    /// RULE: a member the operation's input declares `@required` that the request left out
    /// is refused with the sentence naming that parameter — the parameter alone, whatever
    /// form the addressed operation states a refused value in — where the operation states
    /// such a sentence, and left to the framework's counted envelope where it does not.
    ///
    /// The rows differ along what the rule generalises over: which member was omitted, the
    /// depth it sits at, whether it is an element of a submitted collection, how many
    /// members one request left out, and both forms a sentence states a value in. The
    /// closing rows are the other surface, which records the same omission in the
    /// framework's envelope.
    #[test]
    fn an_absent_required_member_is_refused_naming_the_parameter() {
        // (case, the violations one request broke, the message the refusal states)
        let rows: Vec<ClauseRow> = vec![
            (
                "a top-level member the request left out",
                vec![absent("target")],
                "Missing required parameter: 'Target'.",
            ),
            (
                "another top-level member, of another operation",
                vec![absent("standardsArn")],
                "Missing required parameter: 'StandardsArn'.",
            ),
            (
                "a member nested inside a submitted structure",
                vec![absent("destination.s3.bucketArn")],
                "Missing required parameter: 'Destination.S3.BucketArn'.",
            ),
            (
                "a member of an element of a submitted list",
                vec![absent("standardsSubscriptionRequests.1.member.standardsArn")],
                "Missing required parameter: 'StandardsSubscriptionRequests[0].StandardsArn'.",
            ),
            (
                "two members left out at once: the first is the one stated",
                vec![absent("target"), absent("configurationPolicyIdentifier")],
                "Missing required parameter: 'Target'.",
            ),
        ];

        for (case, refused, message) in rows {
            for submitted in [Submitted::Quoted, Submitted::Withheld] {
                let actual = stated_for(&refused, refusing(submitted));
                assert_eq!(
                    actual.as_deref(),
                    Some(message),
                    "case {case:?} ({submitted:?}): expected {message:?}, got {actual:?}"
                );
            }
            // The surface that records an omission in the framework's counted envelope
            // states nothing of its own about the same refusal.
            for submitted in [Submitted::Quoted, Submitted::Withheld] {
                let actual =
                    stated_for(&refused, recording_an_omission_in_the_envelope(submitted));
                assert!(
                    actual.is_none(),
                    "case {case:?} ({submitted:?}): expected the framework's own envelope, \
                     got {actual:?}"
                );
            }
        }
    }

    /// A value this walk renders no text for is declined by the form that QUOTES the value
    /// — rather than quoting text the caller never sent — and answered by the form that
    /// names the requirement alone, which states no value to begin with.
    #[test]
    fn a_value_with_no_rendering_is_declined_only_where_the_sentence_quotes_it() {
        let refused = vec![(
            Violation {
                path: "maxResults".to_string(),
                kind: ViolationKind::MaxValue("100".into()),
                value: None,
                sensitive: false,
            },
            SubmittedEcho::Unrendered,
        )];

        // (case, the form, the message the refusal states, or `None` when it is declined)
        for (case, submitted, message) in [
            ("the form that quotes the value", Submitted::Quoted, None),
            (
                "the form that withholds it",
                Submitted::Withheld,
                Some("Invalid parameter 'MaxResults'. Value is greater than maximum value: 100."),
            ),
        ] {
            let actual = stated_for(&refused, refusing(submitted));
            assert_eq!(
                actual.as_deref(),
                message,
                "case {case:?}: expected {message:?}, got {actual:?}"
            );
        }
    }

    /// A value the model marks `@sensitive` is never quoted back, whichever form the
    /// addressed operation states: the sentence names the parameter and the bound, and the
    /// value the caller sent appears nowhere in it.
    #[test]
    fn a_sensitive_value_is_never_quoted_back() {
        let submitted_value = "4242424242424242";
        for (case, submitted) in [
            ("the form that quotes a value", Submitted::Quoted),
            ("the form that withholds it", Submitted::Withheld),
        ] {
            let refused = vec![(
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("100".into()),
                    value: Some(submitted_value.to_string()),
                    sensitive: true,
                },
                SubmittedEcho::Rendered(submitted_value.to_string()),
            )];
            let actual = stated_for(&refused, refusing(submitted));
            assert_eq!(
                actual.as_deref(),
                Some("Invalid parameter 'MaxResults'. Value is greater than maximum value: 100."),
                "case {case:?}: expected the requirement without the value, got {actual:?}"
            );
        }
    }

    /// RULE: every operation names the client-input error ITS OWN model declares —
    /// `ValidationException` where it declares one, `InvalidInputException` where it
    /// declares that instead, and nothing at all where it declares neither.
    ///
    /// Read off the MODEL rather than from a second list written here, so an operation whose
    /// error list changes fails here instead of silently answering a shape it does not
    /// declare. Every operation the model declares is checked, which is what makes the rule
    /// a statement about the whole surface rather than about the operations a recording
    /// covers.
    #[test]
    fn every_operation_names_the_client_input_error_its_model_declares() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let mut checked = 0usize;
        for (id, shape) in shapes {
            if shape["type"] != "operation" {
                continue;
            }
            let operation = id.rsplit('#').next().unwrap_or_default();
            let declared: Vec<&str> = shape["errors"]
                .as_array()
                .map(|errors| {
                    errors
                        .iter()
                        .filter_map(|error| error["target"].as_str())
                        .filter_map(|target| target.rsplit('#').next())
                        .collect()
                })
                .unwrap_or_default();
            let expected = if declared.contains(&"ValidationException") {
                Some(Named::ValidationException)
            } else if declared.contains(&"InvalidInputException") {
                Some(Named::InvalidInputException)
            } else {
                None
            };
            checked += 1;
            assert_eq!(
                refusal_of(operation).named,
                expected,
                "case {operation}: its model declares {declared:?}, so its refusal names \
                 {expected:?}"
            );
        }
        assert!(
            checked > 100,
            "case the model's surface: expected this service's operations, got {checked}"
        );
    }

    /// RULE behind [`parameter`]: every member this model declares begins with a capital,
    /// so restoring the capital the framework's walk lowercased recovers the API spelling
    /// exactly.
    ///
    /// Read off the MODEL rather than from a list written here, so a model that grows a
    /// member spelled another way fails here instead of silently naming a parameter no
    /// caller can find. The names a COLLECTION declares (`member`, `key`, `value`) are the
    /// walk's own steps rather than parameters of the API, and are folded away before a
    /// parameter is spelled, so only structure and union members are held to the rule.
    #[test]
    fn every_modelled_member_is_declared_capitalised() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let mut checked = 0usize;
        for (id, shape) in shapes {
            if shape["type"] != "structure" && shape["type"] != "union" {
                continue;
            }
            let Some(members) = shape["members"].as_object() else {
                continue;
            };
            for name in members.keys() {
                checked += 1;
                assert_eq!(
                    name.as_str(),
                    capitalised(name),
                    "case {id}${name}: every member of this model is declared with a \
                     capital, so the walk's lowerCamel path can be restored to it"
                );
            }
        }
        assert!(
            checked > 100,
            "case the model's members: expected this model's structures to declare members, \
             got {checked}"
        );
    }

    /// RULE: a COLLECTION outside a `@length` bound is refused with the sentence naming the
    /// parameter, the SIZE the request carried and the bound the model declares — whichever
    /// half of the bound was broken, whichever kind of collection carried it, and whatever
    /// its elements were.
    ///
    /// The rows differ along what the rule generalises over: which half of the bound was
    /// broken, a list and a map, the size that was sent, the bound the model declares, the
    /// depth of the member the violation names, and both forms the addressed operation states
    /// a refused VALUE in — which this sentence states no value in at all.
    #[test]
    fn a_collection_outside_its_length_bound_is_refused_naming_the_size_and_the_bound() {
        // (case, the violations one request broke, the message)
        let rows: Vec<ClauseRow> = vec![
            (
                "an empty list where the model admits one element",
                vec![collection("actions", ViolationKind::MinLength(1), 0, "items")],
                "Invalid parameter 'Actions'. Size '0' is less than minimum value: 1.",
            ),
            (
                "two elements where the model admits one",
                vec![collection("actions", ViolationKind::MaxLength(1), 2, "items")],
                "Invalid parameter 'Actions'. Size '2' is greater than maximum value: 1.",
            ),
            (
                "an empty list of another member, with another floor",
                vec![collection(
                    "standardsSubscriptionArns",
                    ViolationKind::MinLength(1),
                    0,
                    "items",
                )],
                "Invalid parameter 'StandardsSubscriptionArns'. Size '0' is less than \
                 minimum value: 1.",
            ),
            (
                "a map past its entry ceiling",
                vec![collection("tags", ViolationKind::MaxLength(50), 51, "entries")],
                "Invalid parameter 'Tags'. Size '51' is greater than maximum value: 50.",
            ),
            (
                "a collection nested inside a submitted structure",
                vec![collection(
                    "criteria.compositeFilters",
                    ViolationKind::MinLength(1),
                    0,
                    "items",
                )],
                "Invalid parameter 'Criteria.CompositeFilters'. Size '0' is less than \
                 minimum value: 1.",
            ),
        ];

        for (case, refused, message) in rows {
            for submitted in [Submitted::Quoted, Submitted::Withheld] {
                let actual = stated_for(&refused, refusing(submitted));
                assert_eq!(
                    actual.as_deref(),
                    Some(message),
                    "case {case:?} ({submitted:?}): expected {message:?}, got {actual:?}"
                );
            }
        }
    }

    /// RULE: a STRING outside a `@length` bound is refused with the sentence naming the
    /// parameter, the value the request carried (where the addressed operation quotes one)
    /// and the longest — or shortest — value the member's published constraints describe:
    /// the repetition of a `@pattern` that anchors the whole value where the member declares
    /// one, and the `@length` bound otherwise.
    ///
    /// The rows differ along what the rule generalises over: which half of the bound was
    /// broken, which member carried the value, whether that member's own pattern publishes
    /// the length as well, how far outside the bound the value fell, and both forms the
    /// addressed operation states a value in. `ClientToken` is the member whose pattern
    /// publishes a length (`@length 1..63`, `@pattern ^[\x21-\x7E]{1,64}$`), and the bound
    /// it states is the pattern's WHATEVER the value was — which is why one value past
    /// `@length`'s own maximum and one past the pattern's both read '64'.
    #[test]
    fn a_string_outside_its_length_bound_is_refused_naming_the_value_and_the_length() {
        // (case, the violations one request broke, the sentence quoting the value, the
        // sentence of the operation that withholds it)
        let rows: Vec<QuotedAndWithheldRow> = vec![
            (
                "an empty string where the member's pattern admits one character",
                vec![violation("clientToken", ViolationKind::MinLength(1), "")],
                "Invalid parameter 'ClientToken'. '' is shorter than minimum length: '1'.",
                "Invalid parameter 'ClientToken'. Value is shorter than minimum length: '1'.",
            ),
            (
                "a string past a bound no pattern of its member publishes",
                vec![violation("nextToken", ViolationKind::MaxLength(3), "abcdefg")],
                "Invalid parameter 'NextToken'. 'abcdefg' is longer than maximum length: '3'.",
                "Invalid parameter 'NextToken'. Value is longer than maximum length: '3'.",
            ),
            (
                "a string past its member's @length maximum alone",
                vec![violation("clientToken", ViolationKind::MaxLength(63), "probe-token")],
                "Invalid parameter 'ClientToken'. 'probe-token' is longer than maximum \
                 length: '64'.",
                "Invalid parameter 'ClientToken'. Value is longer than maximum length: '64'.",
            ),
            (
                "a string past the length its own @pattern publishes as well",
                vec![
                    violation("clientToken", ViolationKind::MaxLength(63), "probe-token"),
                    violation(
                        "clientToken",
                        ViolationKind::Pattern("^[\\x21-\\x7E]{1,64}$".into()),
                        "probe-token",
                    ),
                ],
                "Invalid parameter 'ClientToken'. 'probe-token' is longer than maximum \
                 length: '64'.",
                "Invalid parameter 'ClientToken'. Value is longer than maximum length: '64'.",
            ),
        ];

        for (case, refused, quoted, withheld) in rows {
            for (submitted, message) in [
                (Submitted::Quoted, quoted),
                (Submitted::Withheld, withheld),
            ] {
                let actual = stated_for(&refused, refusing(submitted));
                assert_eq!(
                    actual.as_deref(),
                    Some(message),
                    "case {case:?} ({submitted:?}): expected {message:?}, got {actual:?}"
                );
            }
        }
    }

    /// A size this walk rendered no text for is declined rather than counted from text
    /// nobody sent.
    #[test]
    fn a_length_violation_with_no_rendering_is_declined() {
        let refused = vec![(
            Violation {
                path: "actions".to_string(),
                kind: ViolationKind::MinLength(1),
                value: None,
                sensitive: false,
            },
            SubmittedEcho::Unrendered,
        )];
        let actual = stated_for(&refused, refusing(Submitted::Quoted));
        assert!(
            actual.is_none(),
            "case a length violation with no rendering: expected the framework's own \
             envelope, got {actual:?}"
        );
    }

    /// RULE: the cross-account membership surface words a refused parameter its own way —
    /// the parameter named in the lowerCamel spelling it states one in, and neither the
    /// value the request carried nor the bound it broke.
    ///
    /// The rows differ along what the rule generalises over: which half of the bound was
    /// broken, which member carried the value, how far outside the bound it fell, and both
    /// forms the addressed operation states a refused value in.
    #[test]
    fn the_membership_surface_words_a_parameter_outside_its_bounds_as_out_of_bounds() {
        // (case, the violations one request broke, the message)
        let rows: Vec<ClauseRow> = vec![
            (
                "a page size at zero, below its floor",
                vec![violation("maxResults", ViolationKind::MinValue("1".into()), "0")],
                "The request is rejected because the parameter maxResults is out-of-bounds.",
            ),
            (
                "a page size one past its ceiling",
                vec![violation(
                    "maxResults",
                    ViolationKind::MaxValue("50".into()),
                    "51",
                )],
                "The request is rejected because the parameter maxResults is out-of-bounds.",
            ),
            (
                "a page size far past its ceiling",
                vec![violation(
                    "maxResults",
                    ViolationKind::MaxValue("50".into()),
                    "2147483647",
                )],
                "The request is rejected because the parameter maxResults is out-of-bounds.",
            ),
            (
                "another member, with another bound",
                vec![violation(
                    "accountDetails.1.member.severity",
                    ViolationKind::MinValue("1".into()),
                    "0",
                )],
                "The request is rejected because the parameter accountDetails[0].severity \
                 is out-of-bounds.",
            ),
        ];

        for (case, refused, message) in rows {
            for submitted in [Submitted::Quoted, Submitted::Withheld] {
                let actual = stated_for(&refused, worded_by_the_membership_surface(submitted));
                assert_eq!(
                    actual.as_deref(),
                    Some(message),
                    "case {case:?} ({submitted:?}): expected {message:?}, got {actual:?}"
                );
                let sentence = actual.unwrap_or_default();
                for withheld in ["Invalid parameter", "is less than", "is greater than"] {
                    assert!(
                        !sentence.contains(withheld),
                        "case {case:?}: that surface states neither the value nor the bound, \
                         got {sentence:?}"
                    );
                }
            }
        }
    }

    /// RULE: a query value the member's modelled number cannot hold is refused with the
    /// sentence the serving surface states for it — the parameter, and the value the caller
    /// sent where that surface quotes one — never the framework's own codec diagnostic.
    ///
    /// The rows differ along what the rule generalises over: the text that was sent (a word,
    /// an empty value, a fraction, a value past the modelled width), a value that IS a number
    /// and is therefore not refused, and both vocabularies. The page size is read off a real
    /// operation's input schema, so the member this is about is the model's own.
    #[test]
    fn an_unreadable_query_number_is_refused_naming_the_parameter() {
        // (case, the value bound to MaxResults, the sentence naming the parameter, the
        // sentence the membership surface states) — `None` for a value the read admits.
        let rows: &[(&str, &str, Option<&str>, Option<&str>)] = &[
            (
                "a word where a page size is bound",
                "fifty",
                Some("Invalid parameter 'MaxResults'. Expected a number, value was a fifty."),
                Some(
                    "The request is rejected because the parameter maxResults has an invalid \
                     value.",
                ),
            ),
            (
                "a fractional page size",
                "2.5",
                Some("Invalid parameter 'MaxResults'. Expected a number, value was a 2.5."),
                Some(
                    "The request is rejected because the parameter maxResults has an invalid \
                     value.",
                ),
            ),
            (
                "a page size past the modelled width",
                "2147483648",
                Some(
                    "Invalid parameter 'MaxResults'. Expected a number, value was a \
                     2147483648.",
                ),
                Some(
                    "The request is rejected because the parameter maxResults has an invalid \
                     value.",
                ),
            ),
            ("a page size that is a number", "10", None, None),
        ];

        for &(case, value, naming, membership) in rows {
            let mut req = RtRequest::new(::aws_smithy_types::body::SdkBody::empty());
            req.set_method("GET").expect("a valid method");
            req.set_uri(format!("/invitations?MaxResults={value}"))
                .expect("a valid uri");
            let schema = crate::ops::types::LIST_INVITATIONS_INPUT_SCHEMA;

            let actual = unreadable_number(schema, &req, refusing(Submitted::Quoted));
            assert_eq!(
                actual.as_deref(),
                naming,
                "case {case:?}: expected {naming:?}, got {actual:?}"
            );
            let actual = unreadable_number(
                schema,
                &req,
                worded_by_the_membership_surface(Submitted::Quoted),
            );
            assert_eq!(
                actual.as_deref(),
                membership,
                "case {case:?}: expected {membership:?}, got {actual:?}"
            );
            // The operations that WITHHOLD the value state no sentence for this class at all.
            assert_eq!(
                unreadable_number(schema, &req, refusing(Submitted::Withheld)),
                None,
                "case {case:?}: the surface that withholds a value states nothing here"
            );
        }
    }

    /// RULE behind [`pattern_length_bounds`]: a `@pattern` publishes a LENGTH only where it
    /// anchors the whole value and repeats ONE character, so the count it states is a count
    /// of characters.
    ///
    /// The rows span what the rule generalises over: a class, an escaped character, a `.`, a
    /// repetition of a GROUP (which counts groups, not characters), an expression with more
    /// than the repetition in it, an unanchored one and one with no repetition at all.
    #[test]
    fn a_pattern_publishes_a_length_only_where_its_repetition_counts_characters() {
        // (case, the pattern, the bounds it publishes)
        type PatternRow = (&'static str, &'static str, Option<(i64, i64)>);
        let rows: &[PatternRow] = &[
            (
                "a class repeated over the whole value",
                "^[\\x21-\\x7E]{1,64}$",
                Some((1, 64)),
            ),
            ("a class with its own bounds", "^[a-z0-9]{3,128}$", Some((3, 128))),
            ("one escaped character", "^\\w{2,8}$", Some((2, 8))),
            ("any character", "^.{1,32}$", Some((1, 32))),
            ("a repeated GROUP, which counts groups", "^(ab){1,64}$", None),
            (
                "a class followed by another atom",
                "^[a-z]{1,8}[0-9]$",
                None,
            ),
            ("an expression that anchors neither end", "[a-z]{1,8}", None),
            ("an expression with no repetition", "^[a-z]+$", None),
            ("the whole-value pattern of a name", "\\S", None),
        ];

        for (case, pattern, expected) in rows.iter().copied() {
            let actual = pattern_length_bounds(pattern);
            assert_eq!(
                actual, expected,
                "case {case:?} ({pattern}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE behind [`IDEMPOTENCY_TOKEN_MEMBER`]: every operation that states request checks
    /// of its own DECLARES the idempotency token those checks require — the member reported
    /// absent is a member of that operation's own input, and is that input's idempotency
    /// token.
    ///
    /// Read off the MODEL rather than from a second list here, so an operation whose input
    /// stops declaring the member fails here instead of silently refusing every request for
    /// a parameter it has none of.
    #[test]
    fn every_operation_stating_its_own_checks_declares_the_token() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        for (operation, _) in STATING_ITS_OWN_REQUEST_CHECKS {
            let input = shapes
                .iter()
                .find(|(id, shape)| {
                    shape["type"] == "operation" && id.rsplit('#').next() == Some(*operation)
                })
                .and_then(|(_, shape)| shape["input"]["target"].as_str())
                .expect("an operation of this model names its input shape");
            let declared = shapes[input]["members"]
                .as_object()
                .expect("an input shape declares members");
            assert!(
                declared.contains_key(IDEMPOTENCY_TOKEN_MEMBER),
                "case {operation}: its input {input} declares {:?}, so it cannot be refused \
                 for an absent {IDEMPOTENCY_TOKEN_MEMBER}",
                declared.keys().collect::<Vec<_>>()
            );
            assert!(
                declared[IDEMPOTENCY_TOKEN_MEMBER]["traits"]
                    .get("smithy.api#idempotencyToken")
                    .is_some(),
                "case {operation}: the member those checks require is that input's \
                 idempotency token"
            );
        }
    }

    /// RULE behind [`CHOOSING_BETWEEN`]: every union choice this layer states a refusal for
    /// is one the MODEL declares — the operation's input declares that member, the member
    /// targets a union, and the union declares those members in that order.
    ///
    /// Read off the model rather than from a second list written here, so a union whose
    /// members change fails here instead of naming a choice the API does not offer.
    #[test]
    fn every_union_choice_is_declared_by_its_operation() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        for (operation, choosing) in CHOOSING_BETWEEN {
            let input = shapes
                .iter()
                .find(|(id, shape)| {
                    shape["type"] == "operation" && id.rsplit('#').next() == Some(*operation)
                })
                .and_then(|(_, shape)| shape["input"]["target"].as_str())
                .expect("an operation of this model names its input shape");
            let target = shapes[input]["members"][choosing.parameter]["target"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {operation}: its input {input} declares {}", choosing.parameter)
                });
            assert_eq!(
                shapes[target]["type"], "union",
                "case {operation}: {} targets {target}, which this layer refuses as a union",
                choosing.parameter
            );
            let declared: Vec<&str> = shapes[target]["members"]
                .as_object()
                .expect("a union declares members")
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(
                choosing.members, &declared[..],
                "case {operation}: expected the members {target} declares, got the recorded ones"
            );
        }
    }
}
