// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-configservice-starlingdoveservice` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — EDITED HERE: the key and the handler stay the generated
//!   table's, but every modelled operation is served through [`WithSubmittedValues`], so
//!   a request refused before its handler ran quotes the value the CALLER submitted
//!   rather than the framework's elided rendering of it, and every one of them is served
//!   behind IAM's authorization decision ([`authorization`], and the section below).
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ## The authorization layer every handler runs under
//!
//! AWS decides authorization at the IAM layer, in front of the service: a caller whose
//! identity-based policies do not grant the action — or that an explicit `Deny` covers —
//! is refused `AccessDeniedException` and the call performs nothing, so a refused delete
//! leaves the resource behind and a refused write stores nothing. That decision is a
//! property of the request's identity, the action it names and the resource it addresses
//! rather than of what a handler goes on to do, so it is taken ONCE for every operation of
//! this service, in [`WithSubmittedValues`] through the one gate [`authorization`] holds,
//! and nowhere else.
//!
//! It is taken on the requests this service can READ: the resource a request is judged
//! against is the one its input names, so a body no modelled input can be read from keeps
//! the request layers' own refusals below.
//!
//! ## This service's edited seam: how a broken constraint is stated
//!
//! Two layers refuse a request before any handler runs, and they are not the same error
//! class: a body value the modelled member it is bound to cannot be READ from never became
//! a value at all, so it is the PROTOCOL's own marshalling failure
//! ([`unreadable_values`], asked first for every modelled operation), while a value that
//! WAS read and then broke a rule the model declares is the constraint refusal the rest of
//! this file words.
//!
//! A request-validation refusal is BUILT FROM THE REQUEST — it names the member that
//! failed and the constraint it failed — so its rendering is part of the contract, and
//! Config's differs from the framework's conventional one in four ways, each a
//! property of the member or of the model rather than of one request:
//!
//! 1. a `@pattern` is advertised as the expression a value must satisfy, WITHOUT the
//!    whole-value `^`/`$` anchors the public model spells it with ([`unanchored`]) — and a
//!    member carrying a Config RULE NAME advertises an expression the public model does not
//!    spell at all: the REMEDIATION surface advertises the published whole-value spelling of
//!    the `@pattern` that shape declares, which the model carries reduced to the fragment a
//!    value has to contain ([`CONFIG_RULE_NAME_EXPRESSION`], over
//!    [`NON_BLANK_RULE_NAME_INPUTS`]), while every other operation carrying such a name
//!    advertises the CHARACTER SET Config writes rule names with
//!    ([`crate::state::CONFIG_RULE_NAME_EXPRESSION`]) — at a MEMBER carrying one and in the
//!    ELEMENT set of a collection of them alike;
//! 2. a member refused by Config's OWN request validation rather than at the protocol
//!    boundary is named by its declared name, read off the model's schema — `QueryName`,
//!    not the path `storedQuery.queryName`, and `MaxResults`, not `maxResults` — with the
//!    model's pattern verbatim, whether the input carries it inside a WRAPPER structure
//!    ([`wrapped_member`]) or directly ([`declared_member`], over
//!    [`SERVICE_VALIDATED_INPUTS`]); a member of every OTHER input is named by the request
//!    path the boundary reports it at, lowerCamel and dotted from the input's own member
//!    (`configRule.maximumExecutionFrequency`), so a caller is told which field of which
//!    structure was rejected;
//! 3. the value submitted at a member Config does not echo back
//!    ([`WITHHELD_MEMBERS`]) is withheld: the clause states the position and the
//!    constraint alone;
//! 4. a value is stated against EVERY constraint of its member it broke, one clause
//!    each — including the length an account id's twelve digits fix
//!    ([`implied_account_id_length`]), the characters a region name is written with
//!    ([`region_character_set`]) and an expression the framework's walk DECLARES and cannot
//!    apply ([`unapplied_expressions`]) — so a member can account for more than one of
//!    the validation errors the envelope counts;
//! 5. a value outside the modelled `ResourceType` value set is refused with Config's
//!    own fixed sentence about a resource type it does not support
//!    ([`UNSUPPORTED_RESOURCE_TYPE_MESSAGE`]) instead of a clause enumerating that
//!    set, wherever a member targeting that shape carries it ([`resource_type_values`])
//!    — except on a discovered-resource LISTING, whose member admits a CloudFormation
//!    registry type name as well, and on a member naming the types a recorder RECORDS,
//!    which admits a type of a service Config records that this model's snapshot does not
//!    list: each judges the name in its own handler;
//! 6. a clause about any OTHER enumerated member lists the values that type admits in
//!    the order this service lists them ([`enum_value_sets`]) rather than the order the
//!    model declares them in;
//! 7. a clause of a refusal Config's own validation states quotes a modelled STRUCTURE the
//!    way the AWS SDKs print one, `<Shape>(<member>=<value>, …)` ([`printing_walk`]), where
//!    one the protocol boundary states prints the object the request was read into
//!    ([`structure_element_identity`]);
//! 8. a `@length` MAXIMUM narrower than the bound the wire applies to a value naming a
//!    Config rule is stated as the wire's, at such a member and in the ELEMENT set of a
//!    collection of those names alike ([`wire_rule_name_bound`]) — and a value inside the
//!    wire's bound breaks no requirement at all, so the request is served past the walk.
//!
//! The status (400) and the error code ([`VALIDATION_EXCEPTION`]) are the framework's
//! own choice for a constraint failure and are unchanged; only the sentence differs.
//! Everything else about a clause — its frame, and the requirement each constraint
//! class states — is read back off the framework's own rendering ([`requirement`]),
//! so a constraint class cannot arrive here with wording of its own.
//!
//! ## The value a clause quotes
//!
//! A clause quotes the value the REQUEST carried, whatever its length — that quoted text
//! is the only place the refusal reports the rejected input back, so a caller comparing it
//! against what it sent has to see its own bytes. The framework's constraint walk stores a
//! BOUNDED rendering of the value on each violation instead, so a value past that bound
//! reaches a renderer as a prefix of itself plus a marker naming its size — text no service
//! emits. The refusal seam above cannot repair that, because it is handed the violations
//! alone and never the request they came from, so each modelled operation is served
//! through [`WithSubmittedValues`], which re-reads the request where the value still
//! exists ([`MAX_QUOTED_VALUE`] bounds what one clause quotes).
//!
//! A clause stated at a LIST member is the same gap with another cause: a `@length` on a
//! list is checked on the member, before the walk descends into the elements, so the only
//! rendering the walk has for the rejected value is the collection's SIZE. Config prints
//! the list itself there, element by element, each element of a list of modelled
//! structures printed as the object the request was read into
//! ([`quoting_the_submitted_list`]).
//!
//! ## A constraint a list's ELEMENTS broke
//!
//! The walk checks a list's element shape on each ELEMENT and reports it there, at an
//! indexed position (`<list>.<n>.member`) and with the one constraint that failed. Config
//! states such a refusal ONCE at the list MEMBER instead — quoting the list the request
//! carried and nesting the WHOLE set an element has to satisfy, closed by the requirement
//! that an element be present at all ([`element_set`]) — so a caller is told what every
//! element of that member has to satisfy, and two offending elements of one list are one
//! validation error rather than two.
//!
//! The grouping itself is `services/common`'s: the element set is read off the model with
//! [`::service_common::validation_message::element_constraint_set`] — except at the one
//! member whose set the WIRE states rather than the model ([`wire_rule_name_bound`]) —
//! nested with
//! `element_set_requirement`, and the element path recognised with
//! [`::service_common::validation::list_of_element`] — the seam a service that words its
//! own sentences is meant to use. The LOOP that assembles the clauses stays here, and that
//! crate's whole-refusal entry points (`aws_validation_refusal_over_elements_*`) are not
//! used, for two reasons neither of them can express: a value outside the modelled
//! `ResourceType` set replaces the WHOLE envelope with Config's own sentence
//! ([`UNSUPPORTED_RESOURCE_TYPE_MESSAGE`]), and an enumerated set is listed in the order
//! this service lists one ([`enum_value_sets`]). Lift those two hooks into that crate and
//! this loop goes with them; do not add a third copy of the grouping.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::{path, EnumTrait};
use aws_smithy_schema_server::ProtocolError;
use rand::Rng;
use smithy_server_runtime::{
    http, BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable,
    Refusal, Refused, Service, Violation, ViolationKind,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

// Whether IAM lets the caller perform the action a request names, decided in front of
// every operation of this service (see the module docs below).
pub mod authorization;
mod enum_value_sets;
// The characters the wire holds a value naming an AWS REGION to, which this model declares no
// expression for.
mod region_character_set;
// The seam a request whose only faults are requirements this service does not apply at the
// wire is served through, past the walk that would refuse it.
mod serving_past_the_walk;
// The modelled `@pattern`s the framework's constraint walk declares and cannot apply, applied
// — so a member's clause set states every expression the model declares for it.
mod unapplied_expressions;
// The modelled bound on how many aggregator names one request may carry, which this service
// does not apply at the wire.
mod unapplied_name_count;
// This service's request-DESERIALIZATION layer: a body value the modelled member it is
// bound to cannot be read from is the PROTOCOL's own marshalling failure rather than a
// constraint break, and is answered under its own error class.
pub mod unreadable_values;
// The length bound the WIRE applies to a value naming ONE Config rule, where this model
// carries that value against a narrower alias.
mod wire_rule_name_bound;

/// The error code this service answers a request its caller is not authorized to perform
/// with, and the status that refusal carries.
///
/// `AccessDeniedException` at HTTP 400 is the AUTHORIZATION layer's answer rather than one
/// of this service's modelled errors — no operation of this model declares an
/// access-denied shape — so it is rendered through the same refusal channel every other
/// pre-dispatch refusal of this `awsJson1_1` service is rendered through, which keeps the
/// envelope the protocol's.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
/// See [`ACCESS_DENIED_EXCEPTION`]. Restated here only to classify the telemetry row for a
/// refusal this file answers.
const ACCESS_DENIED_STATUS: u16 = 400;

/// The error code this service answers a request-validation failure with.
///
/// `ValidationException` is both the code the framework's own refusal renderer picks
/// for a constraint failure on this `awsJson1_1` service and the modelled
/// `com.amazonaws.configservice#ValidationException` (`errorKind` client,
/// `httpError` 400). It is restated here because a chosen [`Refused`] replaces the
/// code and the message TOGETHER, so a reworded message would otherwise drop the
/// code with it.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The HTTP status a request-validation failure is answered with, as the modelled
/// `com.amazonaws.configservice#ValidationException` declares it (`httpError` 400, the
/// default for a client error) and as the framework's refusal channel renders it. Restated
/// here only to classify the telemetry row for a refusal this file answers.
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The largest `@length` maximum any member of this model declares: `TemplateBody`, the
/// CloudFormation template a conformance pack is created from
/// (`smithy_query(query="shape",shape="TemplateBody")` gives `@length` 1..51200).
const LARGEST_DECLARED_LENGTH: usize = 51_200;

/// The largest single value one clause of this service quotes.
///
/// A constraint clause quotes the value the request carried, and a value that BREAKS a
/// declared maximum is longer than that maximum — so a ceiling able to quote the refusal of
/// this model's largest member has to sit above [`LARGEST_DECLARED_LENGTH`]. Twice it, so a
/// value some way past the largest member's bound is still quoted whole while one clause
/// can never carry request-sized content: a MODEL constant rather than a request-sized one.
/// Past it the framework's own bounded rendering stands, which is the fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// The marker that separates a clause's SUBJECT from the requirement it failed.
///
/// Reading the requirement back off the framework's own rendering is what keeps this
/// file from spelling a sentence per constraint class: see [`requirement`].
const CLAUSE_MARKER: &str = " failed to satisfy constraint: ";

/// How a clause names the subject when the submitted value is one Config does not
/// echo back: the input position that failed, and nothing of what was sent there.
const WITHHELD_SUBJECT: &str = "Value at";

/// The members whose submitted value Config does NOT echo into a validation clause,
/// by the lowerCamel name a clause names them with.
///
/// Keyed on the member NAME because that is the only identifier available here:
/// [`Service::override_refusal`] is handed the violations alone, so a top-level
/// member's target shape cannot be looked up (only a wrapped member's can, through
/// [`WRAPPED_SHAPES`]). In this model the name is a faithful key — every member
/// called `ServicePrincipal` targets `com.amazonaws.configservice#ServicePrincipal`
/// (`smithy_query(query="shape", shape="ServicePrincipal")`: a string with
/// `@length(1, 128)` and `@pattern("^[\\w+=,.@-]+$")`), the member
/// `PutServiceLinkedConfigurationRecorder`, `PutThirdPartyServiceLinked
/// ConfigurationRecorder` and `DeleteServiceLinkedConfigurationRecorder` take and the
/// one `ConfigurationRecorder` carries — and no other member of the model bears that
/// name. A refusal of any of them states the position and the constraint alone, which
/// is a property of the member rather than of one request, so it holds wherever that
/// member travels. Every other member keeps the framework's echo of what the caller
/// sent.
///
/// `filterName` is the same kind of key: every member of this model bearing it is the
/// name half of a LIST FILTER and targets that filter's own single-value enumerated type
/// (`smithy_query(query="shape", shape="ConfigurationRecorderFilter,ConnectorFilter")`:
/// `ConfigurationRecorderFilterName` and `ConnectorFilterName`), and no other member of
/// the model bears it. A refusal of a value outside such a set states the position and
/// the set alone — the text the caller sent never became a value of that type, so there
/// is nothing of it to echo back — and it holds at both filters because it is a property
/// of the member rather than of the one operation a recording covers.
///
/// The model carries no `@sensitive` trait anywhere, so this property cannot be
/// derived from it today and each entry rests on the recorded refusal of that member.
/// A further entry is admitted only by the same kind of evidence — a recorded refusal
/// of that member showing the position without the value; where the model ever does
/// mark such members, prefer a trait-derived predicate over extending this list.
const WITHHELD_MEMBERS: [&str; 2] = ["servicePrincipal", "filterName"];

/// The requirement one violation states, read off the framework's OWN rendering of
/// it rather than respelled here.
///
/// `Violation::message` is the single place a constraint class's sentence is written;
/// rendering the violation with NO value attached and no path, then splitting at the
/// LAST [`CLAUSE_MARKER`], recovers that sentence without this file knowing which
/// classes exist ([`ViolationKind`] is `#[non_exhaustive]`, so a class can be added
/// upstream). `rsplit_once` so a requirement that itself contained the marker could
/// not truncate it. This is the "requirement half" that
/// `services/common/src/validation.rs` lists as still to migrate into it; the
/// migration that moves it there owns this copy too.
fn requirement(kind: &ViolationKind) -> Option<String> {
    let rendered = Violation {
        path: String::new(),
        kind: kind.clone(),
        value: None,
        sensitive: false,
    }
    .message();
    rendered
        .rsplit_once(CLAUSE_MARKER)
        .map(|(_, requirement)| requirement.to_string())
}

/// A `@pattern` expression without the whole-value anchors a model spells it with.
///
/// The model writes AWS's implicit whole-value match as an explicit `^…$` pair
/// (`smithy_query(query="shape", shape="AccountId")` gives `^\d{12}$`); the service
/// advertises the expression itself, `\d{12}`. The pair is dropped from the
/// RENDERING only — the check still runs the model's own pattern.
///
/// Only the PAIR is dropped. A pattern anchored at one end is a different expression
/// — `^arn:aws:` matches a prefix, `[0-9]+$` a suffix — and neither spells a
/// whole-value match, so both are emitted verbatim. A `$` escaped by a backslash is a
/// literal dollar inside the expression rather than the end anchor, so a pattern
/// ending in one keeps it.
///
/// MIGRATION NOTE, as `services/common/src/validation.rs` asks of anything that
/// inlines this rule again: its "Still to migrate here" section names the unanchored
/// `@pattern` rendering as one of three parts of a validation message that are the
/// same for EVERY service and belong there, carried inlined in the sibling service
/// crates today (`grep -rln 'fn unanchored' services/*/src`). This is one more such
/// copy, pinned by this service's own recordings, and is to be DELETED by the change
/// that owns that migration rather than copied again. The same holds for
/// [`requirement`] below.
fn unanchored(pattern: &str) -> &str {
    let Some(body) = pattern.strip_prefix('^') else {
        return pattern;
    };
    match body.strip_suffix('$') {
        Some(trimmed) if !ends_with_escape(trimmed) => trimmed,
        // A `^` with no closing `$`: an expression anchored at one end only, kept as
        // the model spells it.
        _ => pattern,
    }
}

/// Whether `text` ends in an escape — an odd number of trailing backslashes, so the
/// character that followed them was escaped.
fn ends_with_escape(text: &str) -> bool {
    text.chars().rev().take_while(|c| *c == '\\').count() % 2 == 1
}

/// The step the validating walk pushes for a collection's element
/// (`<member>.<index>.member`), which is not a member name.
const COLLECTION_STEP: &str = "member";

/// The structures an operation input of this service WRAPS: the shapes a validation
/// path can descend THROUGH, as the model's own schemas.
///
/// They are the model's schemas and not a hand-written list of names, so the declared
/// name of a member is read off the model rather than restored by guesswork — which
/// matters because this model declares its member names in BOTH casings
/// (`smithy_query(query="shape", shape="StoredQuery")` gives `QueryId`, `QueryArn`,
/// `QueryName`, `Description`, `Expression`, while
/// `smithy_query(query="shape", shape="ConfigurationRecorder")` gives `arn`, `name`,
/// `roleARN`, `servicePrincipal`, …). A wrapper this list does not hold yields no
/// declared name, so the clause keeps the framework's own path: the fail-safe
/// direction.
///
/// It is also where an ELEMENT constraint set is read from for a collection a wrapper
/// declares ([`nested_element_set`]): the shape that declares a nested list member is the
/// wrapper it sits in rather than the operation's input, so the FILTER structures this
/// model's reads nest are listed here too.
static WRAPPED_SHAPES: &[&::aws_smithy_schema::Schema] = &[
    &crate::ops::types::AccountAggregationSource::SCHEMA,
    &crate::ops::types::AggregateConformancePackComplianceFilters::SCHEMA,
    &crate::ops::types::AggregateConformancePackComplianceSummaryFilters::SCHEMA,
    &crate::ops::types::AggregateResourceIdentifier::SCHEMA,
    &crate::ops::types::ConfigRule::SCHEMA,
    &crate::ops::types::ConfigRuleComplianceFilters::SCHEMA,
    &crate::ops::types::ConfigRuleComplianceSummaryFilters::SCHEMA,
    &crate::ops::types::ConformancePackComplianceFilters::SCHEMA,
    &crate::ops::types::ConformancePackEvaluationFilters::SCHEMA,
    &crate::ops::types::ConfigurationRecorder::SCHEMA,
    &crate::ops::types::Connector::SCHEMA,
    &crate::ops::types::DeliveryChannel::SCHEMA,
    &crate::ops::types::ExternalEvaluation::SCHEMA,
    &crate::ops::types::OrganizationAggregationSource::SCHEMA,
    &crate::ops::types::RecordingGroup::SCHEMA,
    &crate::ops::types::RecordingMode::SCHEMA,
    &crate::ops::types::RemediationConfiguration::SCHEMA,
    &crate::ops::types::ResourceCountFilters::SCHEMA,
    &crate::ops::types::ResourceDetails::SCHEMA,
    &crate::ops::types::ResourceEvaluationFilters::SCHEMA,
    &crate::ops::types::ResourceFilters::SCHEMA,
    &crate::ops::types::RetentionConfiguration::SCHEMA,
    &crate::ops::types::Scope::SCHEMA,
    &crate::ops::types::ScopeConfiguration::SCHEMA,
    &crate::ops::types::Source::SCHEMA,
    &crate::ops::types::StoredQuery::SCHEMA,
    &crate::ops::types::TemplateSSMDocumentDetails::SCHEMA,
];

/// The declared name of a member the input carries INSIDE a wrapper structure, as the
/// model's own schema spells it. `None` when the violation does not name such a
/// member, when no listed shape can name it, and for every input this service does not
/// validate in its own code ([`SERVICE_VALIDATED_INPUTS`]).
///
/// Config validates such an input itself rather than at the protocol boundary — the
/// model says so for the operation this is recorded on: `ValidationException`'s doc
/// enumerates `PutStoredQuery`'s input-validation failures ("There are missing
/// required fields", "The input value fails the validation"). Its clause names the
/// member the caller has to fix — `QueryName`, not the path `storedQuery.queryName`
/// through the wrapper the operation takes — spelled as the model declares it.
///
/// That naming is the VALIDATOR's, so it reaches only the inputs that validator serves: a
/// nested member of every other input is named by the request path the protocol boundary
/// reports it at, lowerCamel and dotted from the input's own member
/// (`configRule.maximumExecutionFrequency`), which is the only thing telling a caller WHICH
/// field of which structure was rejected. The shared half of the rule is
/// [`declared_member`], which names a member such an input carries directly.
///
/// Only a plain nested MEMBER path qualifies. A path through a collection
/// (`tags.1.member.key`) names a position rather than a member of a wrapper
/// structure, so it keeps the framework's whole path.
fn wrapped_member(
    violation_path: &str,
    input_schema: Option<&'static ::aws_smithy_schema::Schema>,
) -> Option<&'static str> {
    input_schema.filter(|schema| is_service_validated(schema))?;
    let (wrapper, member) = violation_path.rsplit_once('.')?;
    if wrapper.is_empty()
        || member.is_empty()
        || violation_path
            .split('.')
            .any(|segment| segment == COLLECTION_STEP)
    {
        return None;
    }
    // The INNERMOST wrapper is the one that declares the member.
    let wrapper = wrapper.rsplit_once('.').map_or(wrapper, |(_, inner)| inner);
    let shape = WRAPPED_SHAPES
        .iter()
        .copied()
        .find(|shape| path::member(shape.shape_id().shape_name()) == wrapper)?;
    shape.members().iter().copied().find_map(|declared| {
        let name = declared.member_name()?;
        (path::member(name) == member).then_some(name)
    })
}

/// The operation inputs Config validates in its OWN service code rather than at the
/// protocol boundary, as the model's own schemas: the STORED QUERY surface.
///
/// The model says that Config validates such an input itself — `ValidationException`'s doc
/// enumerates the input-validation failures it reports for `PutStoredQuery` ("There are
/// missing required fields", "The input value fails the validation", "You are trying to
/// create more than 300 queries") — and the recorded refusals of that surface show what its
/// own validator states: a member named as the MODEL DECLARES it (`QueryName` inside the
/// wrapper the write takes, `Tags` and `MaxResults` carried directly) and the model's
/// `@pattern` printed verbatim. The property belongs to the validator, so it holds for every
/// operation that surface's validator serves and not only for the two a recording covers.
///
/// An input NOT listed here keeps the boundary's own spelling — the lowerCamel member path —
/// which is the fail-safe direction.
static SERVICE_VALIDATED_INPUTS: &[&::aws_smithy_schema::Schema] = &[
    crate::ops::types::DELETE_STORED_QUERY_INPUT_SCHEMA,
    crate::ops::types::GET_STORED_QUERY_INPUT_SCHEMA,
    crate::ops::types::LIST_STORED_QUERIES_INPUT_SCHEMA,
    crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA,
];

/// Whether `input_schema` is one of the inputs Config validates itself
/// ([`SERVICE_VALIDATED_INPUTS`]).
fn is_service_validated(input_schema: &::aws_smithy_schema::Schema) -> bool {
    SERVICE_VALIDATED_INPUTS.iter().any(|validated| {
        validated.shape_id().shape_name() == input_schema.shape_id().shape_name()
    })
}

/// The declared name of a member an input Config validates itself carries DIRECTLY, as the
/// model's own schema spells it. `None` for every other input, and for a path that names
/// anything but one of that input's own members.
///
/// The wrapper half of the same rule is [`wrapped_member`]: one validator states both, so a
/// member it refuses is named as the model declares it wherever the input carries it.
fn declared_member(
    violation_path: &str,
    input_schema: Option<&'static ::aws_smithy_schema::Schema>,
) -> Option<&'static str> {
    let schema = input_schema.filter(|schema| is_service_validated(schema))?;
    if violation_path.contains('.') {
        return None;
    }
    schema.members().iter().copied().find_map(|declared| {
        let name = declared.member_name()?;
        (path::member(name) == violation_path).then_some(name)
    })
}

/// Whether the value submitted at a violation's member is one Config withholds from
/// a clause. Keyed on the member the path ENDS at, so it holds wherever that member
/// travels — directly on an input or inside a structure the input carries.
///
/// There has to BE a submitted value for withholding to mean anything: an ABSENT
/// member keeps `Value null at '<path>' …`, the cross-service rule
/// `services/common/src/validation.rs` states, because the `null` is a fact of the
/// request's SHAPE rather than a rendering of anything the caller sent.
fn is_withheld(violation: &Violation) -> bool {
    if violation.value.is_none() {
        return false;
    }
    let member = violation
        .path
        .rsplit_once('.')
        .map_or(violation.path.as_str(), |(_, member)| member);
    WITHHELD_MEMBERS.contains(&member)
}

/// One constraint violation as this service states it, or `None` for a class it has
/// no wording for (which lets [`constraint_envelope`] decline the whole refusal and
/// keep the framework's).
///
/// The two renderings are keyed on WHICH VALIDATOR produced the refusal, and each half
/// rests on its own recorded evidence:
/// `config.delete-pending-aggregation-request-malformed-identifiers-rejected` (a top-level
/// `RequesterAccountId` of an input the boundary validates) shows the model's `^\d{12}$`
/// advertised as `\d{12}` under the framework's lowerCamel path, while
/// `config.stored-query-invalid-name-rejected` (a `QueryName` inside the `StoredQuery` the
/// write wraps) shows `^[a-zA-Z0-9-_]+$` printed verbatim beside the member's own declared
/// name — Config's own input validation, which the model's `ValidationException` doc states
/// it performs for that surface ([`SERVICE_VALIDATED_INPUTS`], [`wrapped_member`]). Where
/// neither can name the member, the framework's own clause stands.
fn constraint_clause(
    violation: &Violation,
    input_schema: Option<&'static ::aws_smithy_schema::Schema>,
) -> Option<String> {
    let stated_by_the_service = declared_member(&violation.path, input_schema)
        .or_else(|| wrapped_member(&violation.path, input_schema));
    let (path, kind) = match stated_by_the_service {
        // A member Config's own validator names: its declared name, and the model's
        // `@pattern` printed as the model declares it.
        Some(member) => (
            member.to_string(),
            advertised_rule_name_expression(&violation.kind, input_schema)
                .unwrap_or_else(|| violation.kind.clone()),
        ),
        // A member refused at the boundary: the framework's own path spelling, with a
        // `@pattern` advertised without the model's whole-value anchors, and a `@length`
        // maximum narrower than the one the wire applies to a Config rule name stated as the
        // wire's ([`wire_rule_name_bound`]).
        None => {
            let stated = wire_rule_name_bound::stated_bound(violation)
                .unwrap_or_else(|| violation.kind.clone());
            (violation.path.clone(), advertised(&stated, input_schema))
        }
    };
    if is_withheld(violation) {
        let requirement = requirement(&kind)?;
        return Some(format!(
            "{WITHHELD_SUBJECT} '{path}'{CLAUSE_MARKER}{requirement}"
        ));
    }
    // A class the framework itself has no wording for has none here either: the probe
    // is what lets [`constraint_envelope`] decline the whole refusal.
    requirement(&kind)?;
    // Everything else — the subject, the quoting and the requirement — is the
    // framework's own clause, reached through the same `Violation` the walk
    // produced, so a constraint class cannot arrive here with wording of its own.
    Some(
        Violation {
            path,
            kind,
            value: violation.value.clone(),
            sensitive: violation.sensitive,
        }
        .message(),
    )
}

/// One constraint as this service ADVERTISES it: a `@pattern` without the model's
/// whole-value anchors ([`unanchored`]), and every other class exactly as the walk reported
/// it.
///
/// The one place that mapping is made, so a constraint stated at a member and the same
/// constraint stated inside a collection's set ([`element_requirements`]) cannot advertise
/// one expression two ways.
///
/// An enumerated value set is NOT touched here: the violations this is applied to have
/// already been through [`enum_value_sets::in_stated_order`], and a set read off the MODEL
/// is ordered where it is read ([`element_requirements`]) — so neither path can order one
/// twice.
fn advertised(
    kind: &ViolationKind,
    input_schema: Option<&::aws_smithy_schema::Schema>,
) -> ViolationKind {
    if let Some(stated) = advertised_rule_name_expression(kind, input_schema) {
        return stated;
    }
    match kind {
        ViolationKind::Pattern(pattern) => ViolationKind::Pattern(unanchored(pattern).to_string()),
        other => other.clone(),
    }
}

/// The `@pattern` the model gives Config's rule-name shape
/// (`smithy_query(query="shape", shape="ConfigRuleName")` gives `@length(1, 128)` and
/// `@pattern("\\S")`): a placeholder that says only that the value holds a non-whitespace
/// character, and so states no character rule at all.
const CONFIG_RULE_NAME_PATTERN: &str = r"\S";

/// The expression Config ADVERTISES at a MEMBER carrying a Config rule name whose value
/// broke the `@pattern` that shape declares: AWS's published spelling of that very pattern,
/// which asks for one non-whitespace character anywhere in the value.
///
/// The model reduces AWS's published expression to the fragment a value has to CONTAIN
/// (`smithy_query(query="shape", shape="ConfigRuleName")` gives `@pattern("\\S")`), while
/// the service advertises the whole-value expression AWS documents for that member — the
/// same rule, spelled as the layer that applies it spells it. RECORDED behaviour of this
/// boundary states it this way.
///
/// It is the expression the REMEDIATION surface quotes ([`NON_BLANK_RULE_NAME_INPUTS`]).
/// Every other operation carrying a rule name quotes the character set Config writes rule
/// names with instead ([`crate::state::CONFIG_RULE_NAME_EXPRESSION`]), which is also the set
/// those operations ENFORCE on a value this pattern ADMITS (a name carrying a dot, a colon or
/// interior padding) — so for them one expression answers at both layers.
///
/// Keyed on the `@pattern` the violation carries, which IS the rule-name shape's own
/// ([`implied_account_id_length`] keys the same way), so the expression holds wherever a
/// member targeting that shape travels — directly on an input, inside a wrapper, and in the
/// ELEMENT set of a collection of those names — rather than being a property of one request.
const CONFIG_RULE_NAME_EXPRESSION: &str = r".*\S.*";

/// The operation inputs whose Config-rule-name member advertises the NON-BLANK rule the shape
/// declares ([`CONFIG_RULE_NAME_EXPRESSION`]) rather than the CHARACTER SET Config writes rule
/// names with ([`crate::state::CONFIG_RULE_NAME_EXPRESSION`]): the REMEDIATION surface, all of
/// it.
///
/// Which expression the wire quotes for a rule name is a property of the OPERATION, not of the
/// shape, and the split runs along that surface: the remediation operations quote the
/// non-blank rule and let a name outside the character set reach their own lookup, while every
/// other operation carrying a rule name quotes the set. So the exclusion is stated here, by the
/// operation whose refusal is being worded and read off the model's own schemas, and the
/// character set is what every input NOT listed advertises — rather than a list of the
/// operations a recording happened to cover, which would leave the rest of the class answering
/// a rule this service does not hold them to.
///
/// Every input of that surface is listed, including the three whose rule name arrives inside
/// a wrapper or a list (`PutRemediationConfigurations`, `PutRemediationExceptions`,
/// `DescribeRemediationConfigurations`), so the surface cannot answer two ways depending on
/// which of its operations was called. Source: `grep -l remediation src/ops/*.rs`, the eight
/// operations the model declares for it.
static NON_BLANK_RULE_NAME_INPUTS: &[&::aws_smithy_schema::Schema] = &[
    crate::ops::types::DELETE_REMEDIATION_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::DELETE_REMEDIATION_EXCEPTIONS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_REMEDIATION_CONFIGURATIONS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_REMEDIATION_EXCEPTIONS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_REMEDIATION_EXECUTION_STATUS_INPUT_SCHEMA,
    crate::ops::types::PUT_REMEDIATION_CONFIGURATIONS_INPUT_SCHEMA,
    crate::ops::types::PUT_REMEDIATION_EXCEPTIONS_INPUT_SCHEMA,
    crate::ops::types::START_REMEDIATION_EXECUTION_INPUT_SCHEMA,
];

/// The expression a rule-name clause of the request against `input_schema` advertises: the
/// non-blank rule for the remediation surface ([`NON_BLANK_RULE_NAME_INPUTS`]), else the
/// character set Config writes rule names with.
///
/// A refusal raised with NO input shape in hand — one worded outside an operation's run — keeps
/// the non-blank rule the shape itself declares, which is the fail-safe direction.
fn rule_name_expression(input_schema: Option<&::aws_smithy_schema::Schema>) -> &'static str {
    let Some(schema) = input_schema else {
        return CONFIG_RULE_NAME_EXPRESSION;
    };
    let states_the_shapes_pattern = NON_BLANK_RULE_NAME_INPUTS.iter().any(|listed| {
        listed.shape_id().shape_name() == schema.shape_id().shape_name()
    });
    match states_the_shapes_pattern {
        true => CONFIG_RULE_NAME_EXPRESSION,
        false => crate::state::CONFIG_RULE_NAME_EXPRESSION,
    }
}

/// [`CONFIG_RULE_NAME_EXPRESSION`] as the constraint a clause states, for a violation of the
/// rule-name shape's own `@pattern`; `None` for every other constraint, which is advertised
/// as the model declares it.
fn advertised_rule_name_expression(
    kind: &ViolationKind,
    input_schema: Option<&::aws_smithy_schema::Schema>,
) -> Option<ViolationKind> {
    match kind {
        ViolationKind::Pattern(pattern) if pattern == CONFIG_RULE_NAME_PATTERN => Some(
            ViolationKind::Pattern(rule_name_expression(input_schema).to_string()),
        ),
        _ => None,
    }
}

/// The `@pattern` Config's account-id shape declares
/// (`smithy_query(query="shape", shape="AccountId")`), as the model spells it.
const ACCOUNT_ID_PATTERN: &str = r"^\d{12}$";

/// How long a Config account id is. The pattern above admits exactly twelve digits and
/// every member targeting the shape documents it as "The 12-digit account ID", so the
/// length is a bound of the shape in its own right — one the public model leaves
/// implicit in the pattern and that Config's validator states as its own requirement:
/// a seventeen-character id is refused for the length AND for the pattern, two clauses
/// rather than one.
const ACCOUNT_ID_LENGTH: i64 = 12;

/// The length bound a value at an account-id member broke, as a violation of its own,
/// or `None` when the member is not an account id or its value is twelve characters
/// long (the only length the pattern admits, so the pattern is then the only clause).
///
/// Keyed on the `@pattern` the violation carries, which IS the account-id shape's own:
/// the bound belongs to the shape, so it holds wherever a member targeting it travels
/// rather than being a property of one operation's input.
///
/// A violation at a position INSIDE a collection is left alone: Config states a
/// collection's element constraints against the COLLECTION, as the whole set the
/// element shape declares, which is a rendering the framework's per-element violation
/// cannot be rebuilt into here (`Violation` carries the one element's value, not the
/// collection's). Stating a second per-element clause would move that rendering further
/// from Config's, so the element keeps the framework's single clause.
fn implied_account_id_length(violation: &Violation) -> Option<Violation> {
    let value = violation.value.as_deref()?;
    if violation.kind != ViolationKind::Pattern(ACCOUNT_ID_PATTERN.to_string())
        || violation
            .path
            .split('.')
            .any(|segment| segment == COLLECTION_STEP)
    {
        return None;
    }
    let length = i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
    let kind = match length {
        length if length > ACCOUNT_ID_LENGTH => ViolationKind::MaxLength(ACCOUNT_ID_LENGTH),
        length if length < ACCOUNT_ID_LENGTH => ViolationKind::MinLength(ACCOUNT_ID_LENGTH),
        _ => return None,
    };
    Some(Violation {
        path: violation.path.clone(),
        kind,
        value: violation.value.clone(),
        sensitive: violation.sensitive,
    })
}

/// Every clause ONE violation of the walk states: one per constraint of the member the
/// value broke, the member's BOUNDS before the expression it has to satisfy — the order the
/// validating walk itself checks them in, so a member that declares both reads the same
/// whether the walk found both or this file supplied one of them
/// ([`implied_account_id_length`], [`region_character_set::implied_expression`]).
fn constraint_clauses(
    violation: &Violation,
    input_schema: Option<&'static ::aws_smithy_schema::Schema>,
) -> Option<Vec<String>> {
    let mut clauses = Vec::new();
    if let Some(implied) = implied_account_id_length(violation) {
        clauses.push(constraint_clause(&implied, input_schema)?);
    }
    clauses.push(constraint_clause(violation, input_schema)?);
    if let Some(implied) = region_character_set::implied_expression(violation) {
        clauses.push(constraint_clause(&implied, input_schema)?);
    }
    Some(clauses)
}

/// How Config refuses a value that is no resource type it supports.
///
/// The sentence itself lives in [`crate::state::UNSUPPORTED_RESOURCE_TYPE_MESSAGE`], which
/// is where the handlers that judge a resource type NAME themselves read it from (a
/// discovered-resource listing admits a CloudFormation registry type name the modelled
/// enum does not list, so its member carries no enum constraint at this boundary); this
/// seam states the same sentence for the members whose value set the boundary still
/// checks, so the two cannot drift.
const UNSUPPORTED_RESOURCE_TYPE_MESSAGE: &str = crate::state::UNSUPPORTED_RESOURCE_TYPE_MESSAGE;

/// The members of this model that carry ONE resource type AND are checked against its
/// value set at this boundary, as the model declares them: where the `ResourceType` value
/// set can be read at runtime.
///
/// Several of them, from unrelated shapes, because this is how the set is reached at
/// all: a member targeting an enumerated shape carries that shape's value set as the
/// constraint the validating walk checks against, so the set is available through the
/// members that target it and not through the shape on its own. Listing more than one
/// means a member renamed or retargeted upstream cannot silently take the rule with it
/// — the others still name the set, and the unit test holds all of them to the same one.
///
/// The two discovered-resource LISTINGS are not here, and neither is `ResourceKey`, the
/// configuration-HISTORY read's own member, nor any member naming the resource types a
/// configuration recorder RECORDS: those members admit a resource type name the modelled set
/// does not carry, or answer about a resource key rather than about the value set, so each
/// carries no enum constraint to read a set off and the name is judged by the handler that
/// was sent it (`crate::state::unsupported_resource_type_refusal` for a name a resource may
/// be held under, `crate::state::unrecordable_resource_type_refusal` for a type a recorder
/// records, and the not-discovered refusal for a resource key).
static RESOURCE_TYPE_MEMBERS: &[(&::aws_smithy_schema::Schema, &str)] = &[
    (
        &crate::ops::types::ResourceCountFilters::SCHEMA,
        "ResourceType",
    ),
    (
        &crate::ops::types::AggregateResourceIdentifier::SCHEMA,
        "ResourceType",
    ),
];

/// The value set the member `member_name` of `schema` admits, as the model's own schema
/// carries it, or `None` when the model declares no such member or attaches no
/// enumerated constraint to it.
fn enum_values(
    schema: &'static ::aws_smithy_schema::Schema,
    member_name: &str,
) -> Option<&'static [&'static str]> {
    let member = schema
        .members()
        .iter()
        .copied()
        .find(|member| member.member_name() == Some(member_name))?;
    let enumerated = member.traits()?.get(&EnumTrait::TRAIT_ID)?;
    Some(enumerated.as_any().downcast_ref::<EnumTrait>()?.values)
}

/// The value set the modelled `ResourceType` admits, read off the model's OWN schemas
/// rather than copied here. `None` when no listed member names it, which leaves the
/// framework's clause standing (the fail-safe direction).
fn resource_type_values() -> Option<&'static [&'static str]> {
    RESOURCE_TYPE_MEMBERS
        .iter()
        .find_map(|(schema, member_name)| enum_values(schema, member_name))
}

/// Whether `violation` is a value outside the modelled `ResourceType` value set.
///
/// Keyed on the SET the violation reports rather than on the member it sits at, because
/// that set identifies the shape the value failed: a resource type reaches an input
/// directly (`resourceType`) and as an element of a list (`resourceTypes.1.member`), and
/// both are the same shape with the same refusal.
fn is_unsupported_resource_type(violation: &Violation) -> bool {
    let ViolationKind::EnumValue(reported) = &violation.kind else {
        return false;
    };
    resource_type_values().is_some_and(|values| {
        reported
            .iter()
            .map(String::as_str)
            .eq(values.iter().copied())
    })
}

/// The element shape's constraint set for the collection member `collection` of a request
/// against `input_schema`: read off the INPUT's own declaration where the input declares that
/// member, and otherwise off the structures this service's inputs nest
/// ([`WRAPPED_SHAPES`]) — the shape that declares a nested list member is the wrapper it sits
/// in, not the input.
///
/// The input is asked FIRST because a member name it declares is the member the request
/// carried: a name a nested structure also declares, with an element set of its own, would
/// otherwise make the set ambiguous and yield none at all
/// ([`::service_common::validation_message::element_constraint_set`] declines a name two
/// shapes declare differently, which is the fail-safe direction). The operation's own schema
/// rather than every input shape of the model, for the same reason: the refusal being worded
/// is that operation's.
fn declared_element_set(
    input_schema: &'static ::aws_smithy_schema::Schema,
    collection: &str,
) -> Option<Vec<ViolationKind>> {
    ::service_common::validation_message::element_constraint_set(&[input_schema], collection)
        .or_else(|| {
            ::service_common::validation_message::element_constraint_set(
                WRAPPED_SHAPES,
                collection,
            )
        })
}

/// The element shape's constraint set with the requirement that an element be PRESENT, which
/// every such set this service states closes with.
///
/// A collection's element set tells a caller what every element of that member has to satisfy,
/// and being present at all is one of those requirements — the one the model leaves implicit
/// in declaring a collection of a scalar shape rather than of an optional one. A set that
/// already states it ([`wire_rule_name_bound::conformance_pack_filter_set`]) is left as it
/// stands, so the requirement is stated once.
fn with_the_element_present(declared: Vec<ViolationKind>) -> Vec<ViolationKind> {
    match declared.last() {
        Some(ViolationKind::MissingRequiredMember) => declared,
        _ => {
            let mut set = declared;
            set.push(ViolationKind::MissingRequiredMember);
            set
        }
    }
}

/// The element shape's constraint set with the LENGTH bounds an account id's twelve digits
/// fix, where the set is an account id's and the model leaves those bounds implicit in its
/// `@pattern` ([`implied_account_id_length`] is the same rule stated at a member).
///
/// Config states a collection's element constraints as the WHOLE set an element has to
/// satisfy, so the bounds belong in it whether the submitted element broke them or not —
/// `@length` before `@pattern`, the order the set is stated in.
fn with_implied_account_id_lengths(declared: &[ViolationKind]) -> Vec<ViolationKind> {
    let bounded = declared.iter().any(|kind| {
        matches!(
            kind,
            ViolationKind::MaxLength(_) | ViolationKind::MinLength(_)
        )
    });
    let mut set: Vec<ViolationKind> = Vec::with_capacity(declared.len() + 2);
    for kind in declared {
        if !bounded && *kind == ViolationKind::Pattern(ACCOUNT_ID_PATTERN.to_string()) {
            set.push(ViolationKind::MaxLength(ACCOUNT_ID_LENGTH));
            set.push(ViolationKind::MinLength(ACCOUNT_ID_LENGTH));
        }
        set.push(kind.clone());
    }
    set
}

/// Every requirement the element shape's constraint set states, each sentence the
/// framework's own ([`requirement`]) over a constraint this service advertises
/// ([`advertised`]) — so a requirement nested in a collection's set reads
/// exactly like the clause a member gets for the same constraint, save for the rule-name
/// `@pattern` that set is recorded stating its own way. `None` for a class this file has no
/// wording for, which leaves the framework's own clause standing.
///
/// The set closes with the requirement that an element be present
/// ([`with_the_element_present`]), whatever the constraints the model declares for it.
///
/// The set comes off the MODEL, so an enumerated one arrives in the order codegen handed it
/// over: it is listed here in the order this service lists a value set
/// ([`enum_value_sets`], whose own derivation is the one home for that order), which is
/// where the clauses the WALK reports get it.
fn element_requirements(
    declared: &[ViolationKind],
    input_schema: Option<&::aws_smithy_schema::Schema>,
) -> Option<Vec<String>> {
    with_the_element_present(with_implied_account_id_lengths(declared))
        .iter()
        .map(|kind| requirement(&advertised(&enum_value_sets::as_stated(kind), input_schema)))
        .collect()
}

/// What Config states for a constraint one of a LIST's ELEMENTS broke: the list MEMBER the
/// clause is stated at — no element position and no `member` step — and the WHOLE set an
/// element has to satisfy, nested inside `Member must satisfy constraint: [ … ]`.
///
/// The set is the element shape's, not the one constraint that happened to fail: the clause
/// tells a caller what every element of that member has to satisfy, so one request breaking
/// two of an element's constraints — and two offending elements of one list — is ONE
/// validation error about one member. It is read off the MODEL
/// ([`declared_element_set`]), because the violation carries only the constraints that
/// FAILED.
///
/// This is the clause's SUBJECT and REQUIREMENT and not the clause: both are decided from
/// the violation's path and the model alone, so they are also the key that recognises two
/// violations of one member as one clause — which is what keeps the quoted list out of the
/// work done per violation ([`constraint_envelope`]).
///
/// `None` — which leaves the framework's own per-element clause standing — when the
/// violation is not at a list element, when no handed-over shape declares that member's
/// element set, or when this file has no wording for a constraint in it.
fn element_set<'v>(
    violation: &'v Violation,
    input_schema: Option<&'static ::aws_smithy_schema::Schema>,
) -> Option<(&'v str, String)> {
    let collection = ::service_common::validation::list_of_element(&violation.path)?;
    // The member as the shape that DECLARES it names it: the tail of the path, so a list
    // nested inside a wrapper structure is looked up on that structure.
    let member = collection
        .rsplit_once('.')
        .map_or(collection, |(_, member)| member);
    let input_schema = input_schema?;
    // A member whose element set the WIRE states rather than the model
    // ([`wire_rule_name_bound`]) states it; every other member's set is read off the model.
    let declared = wire_rule_name_bound::conformance_pack_filter_set(input_schema, collection)
        .or_else(|| declared_element_set(input_schema, member))?;
    let requirements = element_requirements(&declared, Some(input_schema))?;
    Some((
        collection,
        ::service_common::validation_message::element_set_requirement(&requirements),
    ))
}

/// The `ValidationException` message for a refusal: the AWS envelope over one clause
/// per violated constraint, in the order the validating walk found them — except for a
/// resource type Config does not support, whose own fixed sentence replaces the whole
/// envelope.
///
/// A clause about an enumerated member lists the values that type admits in the order this
/// service lists them ([`enum_value_sets::in_stated_order`]), which is applied AFTER the
/// resource-type sentence above: that sentence is chosen by the value set the violation
/// reports, read against the model's own schemas ([`is_unsupported_resource_type`]).
///
/// A constraint one of a LIST's ELEMENTS broke is stated once at the list member
/// ([`element_set`]), which needs the list the request carried (`lists`, collected by the
/// walk that owns every bound on what one clause may quote) and the input shape the element
/// set is read off — so the seam that holds neither, and a list that walk offered no
/// rendering of, keep the framework's own per-element clause instead.
fn constraint_envelope(
    violations: &[Violation],
    lists: &HashMap<String, String>,
    input_schema: Option<&'static ::aws_smithy_schema::Schema>,
) -> Option<String> {
    if violations.iter().any(is_unsupported_resource_type) {
        return Some(UNSUPPORTED_RESOURCE_TYPE_MESSAGE.to_string());
    }
    let mut clauses: Vec<String> = Vec::new();
    // A grouped clause names its member once however many of that member's elements the
    // walk reported. The member and the requirement DECIDE that clause, so they are the key
    // a repeat is recognised by — and the key is formed, and the repeat dropped, BEFORE the
    // clause is built: a request carrying many offending elements of one list then pays for
    // one rendering of that list rather than one per element, and neither the key nor the
    // work per violation is sized by anything the caller sent.
    let mut stated: HashSet<(&str, String)> = HashSet::new();
    let reported = enum_value_sets::in_stated_order(violations);
    for violation in &reported {
        match element_set(violation, input_schema) {
            Some((collection, requirement)) => match lists.get(collection) {
                Some(quoted) if stated.insert((collection, requirement.clone())) => {
                    // The member as the validator that refused it names it: Config's own
                    // validator states the name the model declares ([`declared_member`]).
                    let stated_at = declared_member(collection, input_schema).unwrap_or(collection);
                    clauses.push(format!(
                        "Value '{quoted}' at '{stated_at}'{CLAUSE_MARKER}{requirement}"
                    ));
                }
                // A repeat: that member's clause is already stated, however many of its
                // elements the walk reported.
                Some(_) => {}
                // A list the collecting walk offered no rendering of — a clause may never
                // state a list the caller did not send — so the framework's own
                // per-element clause stands.
                None => clauses.extend(constraint_clauses(violation, input_schema)?),
            },
            None => clauses.extend(constraint_clauses(violation, input_schema)?),
        }
    }
    match clauses.len() {
        0 => None,
        1 => Some(format!("1 validation error detected: {}", clauses[0])),
        n => Some(format!(
            "{n} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// The package Config's own request objects are printed under, as the recorded clause
/// about a list of them spells it.
///
/// It is the service's internal model package — this service's own Smithy service shape
/// is `com.amazonaws.configservice#StarlingDoveService` — and it is FIXED text of the
/// clause rather than anything derived from a request: every element of such a list is
/// printed under it, with the element shape's own name after it
/// ([`structure_element_identity`]).
const SERVICE_OBJECT_PACKAGE: &str = "com.amazonaws.starling.dove";

/// The input list members of this model whose ELEMENT is a modelled structure: the
/// operation input the member sits on, the member as a clause names it, and the element
/// shape's OWN schema — so the class name a clause prints is read off the model rather
/// than typed here, and a shape renamed upstream cannot silently take the rendering with
/// it.
///
/// Keyed on the input as well as the member because one member name covers more than one
/// element shape in this model (`smithy_query(query="operation",
/// operation="BatchGetResourceConfig,DeleteRemediationExceptions")`: `resourceKeys`
/// targets `ResourceKeys` of `ResourceKey` on one and
/// `RemediationExceptionResourceKeys` of `RemediationExceptionResourceKey` on the other).
/// Every row is one of the model's own list members declaring a `@length` bound, so each
/// is a bound a caller can break; the inline test
/// `every_structure_element_list_names_a_member_of_its_input` holds the member names to
/// the model's own schemas. A list member NOT listed here keeps the framework's own
/// rendering, which is the fail-safe direction.
#[allow(clippy::type_complexity)]
static STRUCTURE_ELEMENT_LISTS: &[(
    &::aws_smithy_schema::Schema,
    &str,
    &::aws_smithy_schema::Schema,
)] = &[
    (
        crate::ops::types::BATCH_GET_AGGREGATE_RESOURCE_CONFIG_INPUT_SCHEMA,
        "resourceIdentifiers",
        &crate::ops::types::AggregateResourceIdentifier::SCHEMA,
    ),
    (
        crate::ops::types::BATCH_GET_RESOURCE_CONFIG_INPUT_SCHEMA,
        "resourceKeys",
        &crate::ops::types::ResourceKey::SCHEMA,
    ),
    (
        crate::ops::types::START_REMEDIATION_EXECUTION_INPUT_SCHEMA,
        "resourceKeys",
        &crate::ops::types::ResourceKey::SCHEMA,
    ),
    (
        crate::ops::types::DELETE_REMEDIATION_EXCEPTIONS_INPUT_SCHEMA,
        "resourceKeys",
        &crate::ops::types::RemediationExceptionResourceKey::SCHEMA,
    ),
    (
        crate::ops::types::DESCRIBE_REMEDIATION_EXCEPTIONS_INPUT_SCHEMA,
        "resourceKeys",
        &crate::ops::types::RemediationExceptionResourceKey::SCHEMA,
    ),
    (
        crate::ops::types::DESCRIBE_REMEDIATION_EXECUTION_STATUS_INPUT_SCHEMA,
        "resourceKeys",
        &crate::ops::types::ResourceKey::SCHEMA,
    ),
    (
        crate::ops::types::PUT_REMEDIATION_EXCEPTIONS_INPUT_SCHEMA,
        "resourceKeys",
        &crate::ops::types::RemediationExceptionResourceKey::SCHEMA,
    ),
    (
        crate::ops::types::PUT_REMEDIATION_CONFIGURATIONS_INPUT_SCHEMA,
        "remediationConfigurations",
        &crate::ops::types::RemediationConfiguration::SCHEMA,
    ),
    (
        crate::ops::types::PUT_EVALUATIONS_INPUT_SCHEMA,
        "evaluations",
        &crate::ops::types::Evaluation::SCHEMA,
    ),
    (
        crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
        "tags",
        &crate::ops::types::Tag::SCHEMA,
    ),
    (
        crate::ops::types::PUT_CONFIGURATION_AGGREGATOR_INPUT_SCHEMA,
        "accountAggregationSources",
        &crate::ops::types::AccountAggregationSource::SCHEMA,
    ),
    (
        crate::ops::types::PUT_CONFIGURATION_AGGREGATOR_INPUT_SCHEMA,
        "tags",
        &crate::ops::types::Tag::SCHEMA,
    ),
    (
        crate::ops::types::PUT_CONFORMANCE_PACK_INPUT_SCHEMA,
        "conformancePackInputParameters",
        &crate::ops::types::ConformancePackInputParameter::SCHEMA,
    ),
    (
        crate::ops::types::PUT_CONFORMANCE_PACK_INPUT_SCHEMA,
        "tags",
        &crate::ops::types::Tag::SCHEMA,
    ),
    (
        crate::ops::types::PUT_AGGREGATION_AUTHORIZATION_INPUT_SCHEMA,
        "tags",
        &crate::ops::types::Tag::SCHEMA,
    ),
    (
        crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA,
        "tags",
        &crate::ops::types::Tag::SCHEMA,
    ),
];

/// The most elements one clause prints a list over.
///
/// A list member of this model admits at most 100 elements
/// (`smithy_query(query="shape", shape="ResourceIdentifiersList")` and its siblings), and
/// a value that BREAKS that bound carries more — so a ceiling able to print the refusal of
/// this model's longest list sits above it. Ten times it, so a list some way past the
/// bound is still printed whole while one clause can never carry request-sized content: a
/// MODEL constant rather than a request-sized one. Past it the framework's own count
/// summary stands, which is the fail-safe direction.
const MAX_PRINTED_ELEMENTS: usize = 1_000;

/// The element shape of the list member `path` of `input_schema`, when that member is one
/// of this model's lists of structures ([`STRUCTURE_ELEMENT_LISTS`]).
fn structure_element_shape(
    input_schema: &::aws_smithy_schema::Schema,
    path: &str,
) -> Option<&'static ::aws_smithy_schema::Schema> {
    STRUCTURE_ELEMENT_LISTS
        .iter()
        .find_map(|(input, member, element)| {
            (*member == path
                && input.shape_id().shape_name() == input_schema.shape_id().shape_name())
            .then_some(*element)
        })
}

/// How Config prints ONE element of a list of modelled structures inside a clause: the
/// element's own class — this service's model package and the shape's name — and the
/// identity of the object the request was read into.
///
/// The identity is drawn, not derived: it is the identity of one object of one request's
/// reading, so it is a per-run value carrying nothing of the request, and two elements of
/// one list are two objects. The CLASS is what identifies the value's shape, and it is
/// read off the model's own schema.
fn structure_element_identity(element: &::aws_smithy_schema::Schema) -> String {
    let identity = ::rand::rng().random_range(1..=u32::try_from(i32::MAX).unwrap_or(u32::MAX));
    format!(
        "{SERVICE_OBJECT_PACKAGE}.{}@{identity:x}",
        element.shape_id().shape_name()
    )
}

/// `violation` with the value half of its clause replaced by the LIST the caller
/// submitted, printed element by element, where the validating walk stored its own
/// summary of the list's size.
///
/// A `@length` on a list is checked ON THE MEMBER, before the walk descends into the
/// elements, so the only rendering the walk has for the rejected value is `<n> items` —
/// which is not a value any caller sent. Config prints the list itself there, the way a
/// list prints: `[<element>, <element>, …]`, one entry per submitted element — the elements
/// themselves where the walk collected them (`lists`), each element of a list of modelled
/// structures printed as the object the request was read into
/// ([`structure_element_identity`]), and nothing at all between the brackets for a list the
/// request carried EMPTY. Only that one clause is touched: a violation whose stored value is
/// already the caller's own bytes keeps it, as does a list this file can neither name the
/// element shape of nor read the elements of, and one longer than [`MAX_PRINTED_ELEMENTS`].
fn quoting_the_submitted_list(
    violation: Violation,
    input_schema: &::aws_smithy_schema::Schema,
    lists: &HashMap<String, String>,
) -> Violation {
    let printed = printed_list(&violation, input_schema, lists);
    match printed {
        Some(value) => Violation {
            value: Some(value),
            // The clause states the list the caller submitted, so this value is restored
            // on purpose rather than one the walk withheld.
            sensitive: false,
            ..violation
        },
        None => violation,
    }
}

/// The list `violation` is about, printed element by element, when it is a length clause
/// about a list this file can print.
fn printed_list(
    violation: &Violation,
    input_schema: &::aws_smithy_schema::Schema,
    lists: &HashMap<String, String>,
) -> Option<String> {
    if !matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) {
        return None;
    }
    // The count the walk's own summary states, which is how many elements the request
    // carried at that member.
    let elements =
        ::service_common::validation_message::list_item_count(violation.value.as_deref()?)?;
    if elements > MAX_PRINTED_ELEMENTS {
        return None;
    }
    // The list the collecting walk rendered, where it has one: the elements the caller
    // sent, as that walk reports them at this member.
    if let Some(quoted) = lists.get(&violation.path) {
        return Some(quoted.clone());
    }
    // A list the request carried EMPTY prints as the empty list, whatever its element shape
    // — there is no element to name a class for, and `[]` is what the caller sent.
    if elements == 0 {
        return Some(::service_common::validation::rendered_list(&[]));
    }
    let element = structure_element_shape(input_schema, &violation.path)?;
    let printed: Vec<String> = (0..elements)
        .map(|_| structure_element_identity(element))
        .collect();
    Some(::service_common::validation::rendered_list(
        &printed.iter().map(String::as_str).collect::<Vec<&str>>(),
    ))
}

/// The `com-amazonaws-configservice-starlingdoveservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// Every modelled operation the generated table holds, as a [`WithSubmittedValues`]
    /// wrapper keyed by the routing key the protocol resolves — the key the generated
    /// table itself uses. The wrappers hold no engine and no operation instance: a
    /// request none of them refuses is served by the generated table's own instance, so
    /// there is no second copy of any operation and no second store.
    with_submitted_values: OperationRoutingTable,
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table` as a
/// [`WithSubmittedValues`] wrapper, keyed by the operation's own modelled name — the
/// routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, read off the operation rather than typed again here.
macro_rules! wrap_operations {
    ($table:expr, $gate:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(
                    WithSubmittedValues::of::<crate::ops::$module::$operation<Eng>>(
                        ::std::sync::Arc::clone($gate),
                    ),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// [`wrap_operations`] for the ONE operation a request reaches past the walk when its only
/// fault is the modelled bound this service does not apply at the wire
/// ([`unapplied_name_count`]): the same wrapper, carrying that operation's own seam.
macro_rules! wrap_operation_served_past_the_walk {
    ($table:expr, $gate:expr, $seam:expr, $module:ident :: $operation:ident $(,)?) => {
        $table.add_operation(
            <crate::ops::$module::$operation<Eng> as Operation>::NAME,
            ::std::boxed::Box::new(
                WithSubmittedValues::of_resolving_first::<crate::ops::$module::$operation<Eng>>(
                    ::std::sync::Arc::clone($gate),
                    $seam,
                ),
            ) as ::std::boxed::Box<dyn ErasedOperation>,
        );
    };
}

/// [`wrap_operations`] for the operations whose constraint clause RENDERS the value it
/// quotes ([`printing_walk`]): a list as `[<element>, …]` and a modelled structure as
/// `<Shape>(<member>=<value>, …)`.
///
/// A list of its own, rather than a test of the input schema inside
/// [`WithSubmittedValues::of`], so the rendering walk is compiled for those operations alone
/// — this model declares over a hundred, and a walk instantiated per operation is paid for
/// in every binary that links this crate.
macro_rules! wrap_operations_printing_submitted_values {
    ($table:expr, $gate:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                ::std::boxed::Box::new(
                    WithSubmittedValues::printing::<crate::ops::$module::$operation<Eng>>(
                        ::std::sync::Arc::clone($gate),
                    ),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            with_submitted_values: Self::quoting_submitted_values(&engine),
            entry: crate::ServiceDefinition::new(engine),
        }
    }

    /// The wrapper table: every operation this model declares, so the value a clause
    /// quotes is the submitted one wherever a constraint is broken rather than only on
    /// the operations a recording happened to cover. The inline test
    /// `every_modelled_operation_quotes_the_submitted_value` holds this list to the
    /// model's own surface.
    fn quoting_submitted_values(engine: &Arc<::engine::InMemoryEngine>) -> OperationRoutingTable {
        // The one engine every crate that mounts this service names, spelled once so the
        // operation list below reads as it did when this impl block was generic.
        type Eng = ::engine::InMemoryEngine;
        let mut table = OperationRoutingTable::new();
        // IAM's decision, as ONE closure over the shared engine for the whole service
        // rather than one per operation: it is handed the operation's own name and input
        // schema per request, so the gate below is compiled once however many operations
        // this model declares (see [`AuthorizationGate`]).
        // A handle on the SAME shared engine for the one seam that serves a request past
        // the constraint walk, which needs the operation itself rather than only the walk
        // over its input ([`unapplied_name_count`]).
        let engine_for_the_seam = Arc::clone(engine);
        let engine = Arc::clone(engine);
        let gate: Arc<AuthorizationGate> = Arc::new(move |req, ctx, operation, input| {
            authorization::authorize(
                &*engine,
                ctx,
                operation,
                input,
                req.body().bytes().unwrap_or_default(),
            )
            .err()
        });
        wrap_operations!(
            table,
            &gate,
            associate_resource_types::AssociateResourceTypes,
            batch_get_aggregate_resource_config::BatchGetAggregateResourceConfig,
            batch_get_resource_config::BatchGetResourceConfig,
            delete_aggregation_authorization::DeleteAggregationAuthorization,
            delete_config_rule::DeleteConfigRule,
            delete_configuration_aggregator::DeleteConfigurationAggregator,
            delete_configuration_recorder::DeleteConfigurationRecorder,
            delete_conformance_pack::DeleteConformancePack,
            delete_connector::DeleteConnector,
            delete_delivery_channel::DeleteDeliveryChannel,
            delete_organization_config_rule::DeleteOrganizationConfigRule,
            delete_organization_conformance_pack::DeleteOrganizationConformancePack,
            delete_pending_aggregation_request::DeletePendingAggregationRequest,
            delete_remediation_configuration::DeleteRemediationConfiguration,
            delete_resource_config::DeleteResourceConfig,
            delete_retention_configuration::DeleteRetentionConfiguration,
            delete_service_linked_configuration_recorder::DeleteServiceLinkedConfigurationRecorder,
            deliver_config_snapshot::DeliverConfigSnapshot,
            describe_aggregate_compliance_by_config_rules::DescribeAggregateComplianceByConfigRules,
            describe_aggregate_compliance_by_conformance_packs::DescribeAggregateComplianceByConformancePacks,
            describe_aggregation_authorizations::DescribeAggregationAuthorizations,
            describe_compliance_by_config_rule::DescribeComplianceByConfigRule,
            describe_compliance_by_resource::DescribeComplianceByResource,
            describe_config_rule_evaluation_status::DescribeConfigRuleEvaluationStatus,
            describe_config_rules::DescribeConfigRules,
            describe_configuration_aggregator_sources_status::DescribeConfigurationAggregatorSourcesStatus,
            describe_configuration_recorder_status::DescribeConfigurationRecorderStatus,
            describe_configuration_recorders::DescribeConfigurationRecorders,
            describe_conformance_pack_status::DescribeConformancePackStatus,
            describe_conformance_packs::DescribeConformancePacks,
            describe_delivery_channel_status::DescribeDeliveryChannelStatus,
            describe_delivery_channels::DescribeDeliveryChannels,
            describe_organization_config_rule_statuses::DescribeOrganizationConfigRuleStatuses,
            describe_organization_config_rules::DescribeOrganizationConfigRules,
            describe_organization_conformance_pack_statuses::DescribeOrganizationConformancePackStatuses,
            describe_organization_conformance_packs::DescribeOrganizationConformancePacks,
            describe_pending_aggregation_requests::DescribePendingAggregationRequests,
            describe_remediation_configurations::DescribeRemediationConfigurations,
            describe_retention_configurations::DescribeRetentionConfigurations,
            disassociate_resource_types::DisassociateResourceTypes,
            get_aggregate_compliance_details_by_config_rule::GetAggregateComplianceDetailsByConfigRule,
            get_aggregate_config_rule_compliance_summary::GetAggregateConfigRuleComplianceSummary,
            get_aggregate_conformance_pack_compliance_summary::GetAggregateConformancePackComplianceSummary,
            get_aggregate_discovered_resource_counts::GetAggregateDiscoveredResourceCounts,
            get_aggregate_resource_config::GetAggregateResourceConfig,
            get_compliance_details_by_resource::GetComplianceDetailsByResource,
            get_compliance_summary_by_config_rule::GetComplianceSummaryByConfigRule,
            get_compliance_summary_by_resource_type::GetComplianceSummaryByResourceType,
            get_conformance_pack_compliance_details::GetConformancePackComplianceDetails,
            get_conformance_pack_compliance_summary::GetConformancePackComplianceSummary,
            get_connector::GetConnector,
            get_custom_rule_policy::GetCustomRulePolicy,
            get_discovered_resource_counts::GetDiscoveredResourceCounts,
            get_organization_config_rule_detailed_status::GetOrganizationConfigRuleDetailedStatus,
            get_organization_conformance_pack_detailed_status::GetOrganizationConformancePackDetailedStatus,
            get_organization_custom_rule_policy::GetOrganizationCustomRulePolicy,
            get_resource_config_history::GetResourceConfigHistory,
            get_resource_evaluation_summary::GetResourceEvaluationSummary,
            list_aggregate_discovered_resources::ListAggregateDiscoveredResources,
            list_configuration_recorders::ListConfigurationRecorders,
            list_conformance_pack_compliance_scores::ListConformancePackComplianceScores,
            list_connectors::ListConnectors,
            list_discovered_resources::ListDiscoveredResources,
            list_resource_evaluations::ListResourceEvaluations,
            list_tags_for_resource::ListTagsForResource,
            put_aggregation_authorization::PutAggregationAuthorization,
            put_config_rule::PutConfigRule,
            put_configuration_aggregator::PutConfigurationAggregator,
            put_configuration_recorder::PutConfigurationRecorder,
            put_conformance_pack::PutConformancePack,
            put_connector::PutConnector,
            put_delivery_channel::PutDeliveryChannel,
            put_evaluations::PutEvaluations,
            put_external_evaluation::PutExternalEvaluation,
            put_organization_config_rule::PutOrganizationConfigRule,
            put_organization_conformance_pack::PutOrganizationConformancePack,
            put_remediation_configurations::PutRemediationConfigurations,
            put_resource_config::PutResourceConfig,
            put_retention_configuration::PutRetentionConfiguration,
            put_service_linked_configuration_recorder::PutServiceLinkedConfigurationRecorder,
            put_third_party_service_linked_configuration_recorder::PutThirdPartyServiceLinkedConfigurationRecorder,
            select_aggregate_resource_config::SelectAggregateResourceConfig,
            select_resource_config::SelectResourceConfig,
            start_config_rules_evaluation::StartConfigRulesEvaluation,
            start_configuration_recorder::StartConfigurationRecorder,
            start_resource_evaluation::StartResourceEvaluation,
            stop_configuration_recorder::StopConfigurationRecorder,
            tag_resource::TagResource,
            untag_resource::UntagResource,
        );
        // The one operation whose request is RESOLVED against state before a modelled bound
        // of it is applied: the names a describe carries, whose list maximum Config does not
        // apply at the wire ([`unapplied_name_count`]).
        wrap_operation_served_past_the_walk!(
            table,
            &gate,
            unapplied_name_count::resolving_the_names_first(&engine_for_the_seam),
            describe_configuration_aggregators::DescribeConfigurationAggregators,
        );
        // The operations whose Config RULE NAME this model carries against a narrower alias
        // than the bound the wire applies to such a name ([`wire_rule_name_bound`]): a name
        // past the alias and inside the published bound is RESOLVED against state, so each is
        // served through the same seam over that one rule.
        wrap_operation_served_past_the_walk!(
            table,
            &gate,
            wire_rule_name_bound::resolving_the_compliance_details_rule_first(
                &engine_for_the_seam
            ),
            get_compliance_details_by_config_rule::GetComplianceDetailsByConfigRule,
        );
        wrap_operation_served_past_the_walk!(
            table,
            &gate,
            wire_rule_name_bound::resolving_the_evaluation_results_rule_first(
                &engine_for_the_seam
            ),
            delete_evaluation_results::DeleteEvaluationResults,
        );
        wrap_operation_served_past_the_walk!(
            table,
            &gate,
            wire_rule_name_bound::resolving_the_compliance_pack_first(&engine_for_the_seam),
            describe_conformance_pack_compliance::DescribeConformancePackCompliance,
        );
        wrap_operation_served_past_the_walk!(
            table,
            &gate,
            wire_rule_name_bound::resolving_the_compliance_details_pack_first(
                &engine_for_the_seam
            ),
            get_conformance_pack_compliance_details::GetConformancePackComplianceDetails,
        );
        // The STORED QUERY surface, whose refusals Config states from its own request
        // validation: the same wrapper over the walk that renders the value a clause quotes
        // ([`printing_walk`]). Its inputs are the ones [`SERVICE_VALIDATED_INPUTS`] names,
        // which the inline test `every_service_validated_input_is_an_input_of_this_model`
        // holds to the model's own surface.
        //
        // `StartRemediationExecution` is served through the same walk for the rendering
        // ALONE: the recorded refusal of a resource-key list past its maximum quotes each
        // key as the modelled structure it is rather than as the object the request was read
        // into, which is what that walk renders. Its input is NOT one
        // [`SERVICE_VALIDATED_INPUTS`] names, so its clauses keep the boundary's own member
        // spelling. The remediation-exception WRITE, DELETE and READ and the
        // execution-status read are there for the same rendering and on the same recorded
        // evidence, each quoting its own element shape — `RemediationExceptionResourceKey` on
        // the exception surface and `ResourceKey` on the execution surface, read off the
        // model rather than typed here ([`STRUCTURE_ELEMENT_LISTS`]).
        wrap_operations_printing_submitted_values!(
            table,
            &gate,
            delete_remediation_exceptions::DeleteRemediationExceptions,
            delete_stored_query::DeleteStoredQuery,
            describe_remediation_exceptions::DescribeRemediationExceptions,
            describe_remediation_execution_status::DescribeRemediationExecutionStatus,
            get_stored_query::GetStoredQuery,
            list_stored_queries::ListStoredQueries,
            put_remediation_exceptions::PutRemediationExceptions,
            put_stored_query::PutStoredQuery,
            start_remediation_execution::StartRemediationExecution,
        );
        table
    }
}

/// One modelled operation, served so that a constraint refusal quotes the value the
/// CALLER submitted.
///
/// A Config constraint violation is stated in the AWS envelope
/// (`N validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy
/// constraint: <requirement>`), and the value between the quotes is BUILT FROM THE REQUEST:
/// it is the only place the refusal reports the rejected input back, so a caller that reads
/// it to recover what it sent must see its own bytes. The framework's walk stores a BOUNDED
/// rendering of that value on each violation, so a value past that bound arrives as a
/// prefix of itself followed by a marker naming its size — text no service emits.
///
/// [`Service::override_refusal`] cannot restore it — that seam is handed the violations
/// alone, never the request they came from — so the restoring step happens here, per
/// operation, where the input can be re-read.
///
/// Zero-sized per operation but for the handle on the ONE authorization gate of this
/// service: the wrapper holds no engine and no operation instance, only what the walk needs
/// of the operation — its routing key, its input schema, and the walk over that input
/// ([`CollectingWalk`]). It is ONE type for the whole service rather than one per
/// operation, so the walk below is compiled once however many operations the model
/// declares; a request it does not refuse is handed to the one instance the generated
/// routing table built from the shared engine, so there is no second instance of any
/// operation and no second store.
///
/// # The authorization decision this wrapper takes in front of the handler
///
/// AWS decides authorization at the IAM layer, ahead of the service looking at what a
/// handler would do, so the decision belongs to the request rather than to any one
/// operation: it is taken here for every modelled operation, through the one gate
/// [`authorization`] holds, and nowhere else. It is asked AFTER the request has been read,
/// because the resource IAM judges the action against is a member OF that request.
///
/// Nothing else is re-implemented and no check is repeated with different words: the
/// violations come from the framework's own machinery (the protocol's deserializer and
/// `constraints::validate` over the built input, through
/// [`service_common::validation::refusing_violations_quoting_up_to`]), the clauses and the
/// envelope from [`constraint_envelope`] — the same renderer [`Service::override_refusal`]
/// uses, so the two cannot drift — and the code and status from the framework's refusal
/// channel. The cost is DELIBERATE: a request this wrapper does not refuse is read twice,
/// once here and once in the operation's own sequence, because the framework hands no
/// already-built input to an operation.
struct WithSubmittedValues {
    /// The operation's own modelled name, which is the routing key the generated table
    /// registered it under.
    name: &'static str,
    /// The schema the framework reads a request of this operation into.
    input: &'static aws_smithy_schema::Schema,
    /// The collecting walk over that input ([`CollectingWalk`]).
    collect: CollectingWalk,
    /// The one authorization gate of this service ([`AuthorizationGate`]), shared by every
    /// wrapper rather than built per operation.
    gate: Arc<AuthorizationGate>,
    /// For an operation whose request Config RESOLVES against state before a modelled
    /// bound of it is applied: the judgement over the walk's violations and the serving of
    /// a request every one of them goes unapplied for
    /// ([`serving_past_the_walk::PastTheWalk`]). `None` for every other operation, whose
    /// requests travel into the walk exactly as they arrived.
    past_the_walk: Option<serving_past_the_walk::PastTheWalk>,
}

impl WithSubmittedValues {
    /// The wrapper for one operation type, read off that type rather than typed again.
    fn of<Op: Operation>(gate: Arc<AuthorizationGate>) -> Self {
        Self {
            name: Op::NAME,
            input: Op::INPUT_SCHEMA,
            collect: collecting_walk::<Op>,
            gate,
            past_the_walk: None,
        }
    }

    /// [`Self::of`] for an operation whose request is resolved against state before a
    /// modelled bound of it is applied ([`serving_past_the_walk`]).
    fn of_resolving_first<Op: Operation>(
        gate: Arc<AuthorizationGate>,
        past_the_walk: serving_past_the_walk::PastTheWalk,
    ) -> Self {
        Self {
            past_the_walk: Some(past_the_walk),
            ..Self::of::<Op>(gate)
        }
    }

    /// [`Self::of`] for an operation Config validates in its own service code: the same
    /// wrapper over the walk that RENDERS the value a clause quotes ([`printing_walk`]).
    fn printing<Op: Operation>(gate: Arc<AuthorizationGate>) -> Self {
        Self {
            collect: printing_walk::<Op>,
            ..Self::of::<Op>(gate)
        }
    }
}

/// IAM's decision for one request, over the shared engine the gate was built from: `Some`
/// carries the refusal, `None` means the caller may perform the action.
///
/// A closure rather than a function pointer because it CARRIES that engine, and one closure
/// for the whole service rather than one per operation: the operation's own name and input
/// schema are passed per request, so nothing about it depends on the operation type.
type AuthorizationGate = dyn for<'r> Fn(
        &'r RtRequest,
        &'r OperationContext<'r>,
        &'static str,
        &'static aws_smithy_schema::Schema,
    ) -> Option<authorization::Denied>
    + Send
    + Sync;

impl ErasedOperation for WithSubmittedValues {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // Only the per-operation HALF of the walk is compiled per operation, and it is
        // reached through a function pointer ([`CollectingWalk`]): this service declares
        // over a hundred operations and the rest of the walk is the same for all of them,
        // so [`serving_one_operation`] is compiled ONCE rather than once per operation.
        serving_one_operation(svc, req, ctx, self)
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the request's
    /// routing key names, which is what the model bakes them on, so wrapping an operation
    /// cannot change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// The framework's own collecting walk over ONE operation's input, as the only part of the
/// wrapper above that depends on the operation type.
type CollectingWalk = fn(&dyn Service, &RtRequest) -> (Vec<Violation>, HashMap<String, String>);

/// [`CollectingWalk`] for the operation `Op`: the protocol's own deserializer and the
/// framework's own constraint walk, quoting a value up to [`MAX_QUOTED_VALUE`], with the
/// `@pattern`s that walk declares and cannot apply stated beside the violations it did find
/// ([`unapplied_expressions`]).
fn collecting_walk<Op: Operation>(
    svc: &dyn Service,
    req: &RtRequest,
) -> (Vec<Violation>, HashMap<String, String>) {
    let (violations, lists) =
        ::service_common::validation::refusing_violations_with_lists_quoting_up_to::<Op>(
            svc.definition().protocol(),
            req,
            MAX_QUOTED_VALUE,
        );
    let violations = unapplied_expressions::stated_with_the_expressions_the_walk_cannot_apply::<Op>(
        svc.definition().protocol(),
        req,
        violations,
    );
    (violations, lists)
}

/// How many member POSITIONS one request's values are rendered over ([`printing_walk`]).
///
/// A COMPOSITE renders only where every one of its children was walked, and a clause prints
/// a list of up to [`MAX_PRINTED_ELEMENTS`] elements — every list of structures these inputs
/// carry has a two-member element (a `Tag`, a `ResourceKey`, a
/// `RemediationExceptionResourceKey`), two members and the element itself, so four positions
/// an element leaves room to spare. A MODEL constant: it is computed from the
/// elements a clause may print and from the members the element shape declares, and from
/// nothing a request carries.
const MAX_RENDERED_POSITIONS: usize = 4 * MAX_PRINTED_ELEMENTS;

/// [`CollectingWalk`] for an operation Config validates in its OWN service code: the same
/// framework walk, with the value a clause quotes RENDERED where the walk has only its own
/// summary of a collection — a list as `[<element>, …]` and a modelled structure as
/// `<Shape>(<member>=<value>, …)`, the form the AWS SDKs print a modelled structure in, over
/// the members the request SET.
///
/// That form is the one Config's own validator prints, as the recorded refusal of a tag list
/// past its bound shows; the refusals the protocol BOUNDARY states print such an element as
/// the object the request was read into instead ([`structure_element_identity`]), so the two
/// walks are what keeps one rendering from standing in for the other.
///
/// Everything else is [`collecting_walk`]'s: the same framework deserializer and constraint
/// walk, the same lists a clause stated at a collection member quotes, and the same
/// `@pattern`s that walk declares and cannot apply stated beside the violations it did find
/// ([`unapplied_expressions`]).
fn printing_walk<Op: Operation>(
    svc: &dyn Service,
    req: &RtRequest,
) -> (Vec<Violation>, HashMap<String, String>) {
    let (echoed, lists) =
        ::service_common::validation::refusing_violations_with_mapped_echoes_over::<Op>(
            svc.definition().protocol(),
            req,
            MAX_RENDERED_POSITIONS,
        );
    let violations = echoed
        .into_iter()
        .map(|(violation, echo)| match echo {
            // A value this walk rendered: the clause quotes that rendering.
            ::service_common::validation::SubmittedEcho::Rendered(value) => Violation {
                value: Some(value),
                ..violation
            },
            // An ABSENT member, and a value past the bounds that walk renders within, keep
            // what the validating walk itself stored: the fail-safe direction.
            _ => violation,
        })
        .collect();
    let violations = unapplied_expressions::stated_with_the_expressions_the_walk_cannot_apply::<Op>(
        svc.definition().protocol(),
        req,
        violations,
    );
    (violations, lists)
}

/// Serve one modelled operation through the refusals this file owns — the two request
/// layers and then IAM's authorization decision — and then through the generated operation
/// itself.
///
/// `served` carries everything this body needs OF the operation and nothing that depends on
/// its type: its own routing key and input schema, the walk over that input
/// ([`CollectingWalk`]), IAM's decision ([`AuthorizationGate`]) and the seam for a request
/// whose only fault is a bound this service does not apply ([`unapplied_name_count`]) — so
/// this body is ONE compiled walk for the whole service.
fn serving_one_operation<'r>(
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
    served: &'r WithSubmittedValues,
) -> BoxFuture<'r, RtResponse> {
    Box::pin(async move {
        let WithSubmittedValues {
            name,
            input,
            collect,
            gate,
            past_the_walk,
        } = served;
        let (name, input, collect) = (*name, *input, *collect);
        let gate = &**gate;
        let past_the_walk = past_the_walk.as_ref();
        let started = std::time::Instant::now();
        // The definition is read, used and dropped inside this one block:
        // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the
        // await below would make this future non-`Send`.
        let (refused, serve_past_the_walk) = {
            let definition = svc.definition();
            // The DESERIALIZATION layer runs FIRST: a value the modelled member it is
            // bound to cannot be READ from never became a value at all, so it broke no
            // rule the model declares and is answered under the protocol's own error
            // rather than through the constraint wording below ([`unreadable_values`]).
            if let Some(sentence) = unreadable_values::unreadable_value(
                input,
                req.body().bytes().unwrap_or_default(),
            ) {
                let response = unreadable_values::refusal_response(definition, req, &sentence);
                record_refusal_under(
                    ctx,
                    name,
                    started.elapsed(),
                    unreadable_values::SERIALIZATION_EXCEPTION_STATUS,
                    unreadable_values::SERIALIZATION_EXCEPTION,
                );
                return response;
            }
            let (violations, lists) = collect(svc, req);
            // A request whose ONLY faults are requirements this service does not apply at
            // the wire is not a malformed request at all: it is SERVED, below, past the
            // walk that would refuse it ([`unapplied_name_count`]). Asked before the
            // refusal is worded, only for the one operation that carries the seam, and only
            // for a request that walk found something wrong with.
            let serve_past_the_walk = !violations.is_empty()
                && past_the_walk.is_some_and(|seam| seam.judges(definition.protocol(), req));
            // A clause stated at a LIST member quotes the list the request carried,
            // which the walk has no rendering of: it stores the size of the
            // collection instead ([`quoting_the_submitted_list`]).
            let violations: Vec<Violation> = violations
                .into_iter()
                .map(|violation| quoting_the_submitted_list(violation, input, &lists))
                .collect();
            // A violation set this service has no wording for leaves the request to
            // the layers behind this wrapper, which refuse it in the framework's own
            // envelope: the fail-safe direction.
            let refused = (!serve_past_the_walk)
                .then(|| constraint_envelope(&violations, &lists, Some(input)))
                .flatten()
                .map(|message| {
                    definition.refusal_response(
                        ProtocolError::Invalid(violations),
                        Some(Refused {
                            code: VALIDATION_EXCEPTION.to_string(),
                            message,
                        }),
                        req,
                    )
                });
            (refused, serve_past_the_walk)
        };
        if let Some(response) = refused {
            // The row the framework's own sequence would have recorded for this
            // request, so a refusal answered here is not a hole in the telemetry
            // series.
            record_refusal(ctx, name, started.elapsed());
            return response;
        }
        // IAM's decision, taken before the operation reads or writes anything: whether the
        // caller may perform the action at all is a fact of the CREDENTIAL the request
        // presented and the policies in force on the principal it speaks for rather than of
        // the store the handler would read ([`authorization`]). A refused request never
        // reaches the handler, so it mints nothing, deletes nothing and reports nothing.
        if let Some(denied) = gate(req, ctx, name, input) {
            let response = {
                let definition = svc.definition();
                definition.refusal_response(
                    // An authorization refusal names no member of the request, so it is
                    // rendered from an empty violation list: the envelope and the status
                    // stay the protocol's, and the code and the sentence are this layer's.
                    ProtocolError::Invalid(Vec::new()),
                    Some(Refused {
                        code: ACCESS_DENIED_EXCEPTION.to_string(),
                        message: denied.message(),
                    }),
                    req,
                )
            };
            record_refusal_under(
                ctx,
                name,
                started.elapsed(),
                ACCESS_DENIED_STATUS,
                ACCESS_DENIED_EXCEPTION,
            );
            return response;
        }
        // The request the walk would have refused for a requirement this service does not
        // apply, served by the operation itself — with its success, or with the refusal its
        // values really earn. It stands behind the authorization decision above, so a call
        // the caller may not make is refused rather than served.
        if serve_past_the_walk {
            if let Some(served) = past_the_walk {
                if let Some(response) = served.serving(svc, req, ctx).await {
                    return response;
                }
            }
        }
        // Nothing to state: the request is served by the generated operation, which
        // runs the whole framework sequence (deserialize, validate, handle, serialize)
        // plus its telemetry over the same bytes. Reached through the routing table
        // rather than through `override_operation`, which would route straight back
        // here. Bound in its own statement so nothing borrowed from the definition is
        // held across the await.
        let served = svc.definition().routing_table().get(name);
        match served {
            Some(operation) => operation.run(svc, req, ctx).await,
            // Unreachable in practice: this wrapper is only reachable under the key
            // the generated table registered. Answer the framework's own
            // no-such-operation response rather than inventing one.
            None => svc.definition().routing_error_response(req),
        }
    })
}

/// Record the refusal answered above as the operation row the framework's sequence would
/// have recorded: the same classification (the status and error code of this service's
/// constraint refusal), the same folded handle (this service's signing name and the
/// operation's own name), and the same already-sanitized request metadata. Gated on a
/// client collecting, exactly as the framework gates it.
fn record_refusal(ctx: &OperationContext<'_>, operation: &str, latency: std::time::Duration) {
    record_refusal_under(
        ctx,
        operation,
        latency,
        VALIDATION_EXCEPTION_STATUS,
        VALIDATION_EXCEPTION,
    );
}

/// [`record_refusal`] for a refusal answered under another layer's status and code — the
/// deserialization layer's ([`unreadable_values`]), whose refusal is a different error class
/// from a constraint one and must not be classified as one.
fn record_refusal_under(
    ctx: &OperationContext<'_>,
    operation: &str,
    latency: std::time::Duration,
    status: u16,
    code: &str,
) {
    if !emulator_telemetry::recording_active() {
        return;
    }
    let handle = emulator_telemetry::OperationHandle::folded(
        ctx.identity().signing_name_static(),
        operation,
    );
    emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(emulator_telemetry::OperationFailure::classify(status, code)),
        smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers).into_metadata(),
    );
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — through [`WithSubmittedValues`],
        // so a constraint refusal quotes the value the caller submitted. A key the model
        // does not name resolves to `None` here exactly as it does in the generated table,
        // so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.with_submitted_values.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // Config states such a refusal from the member the request named and the
        // constraint it failed: a member the input carries DIRECTLY keeps the
        // framework's lowerCamel path and advertises a `@pattern` without the
        // model's whole-value `^`/`$` anchors, a member the input carries inside a
        // WRAPPER structure is named by its own declared name with the model's
        // pattern verbatim, a member whose value Config does not echo back
        // ([`WITHHELD_MEMBERS`]) states the position and the constraint alone, and a
        // value that broke several of its member's constraints states one clause for
        // each of them. A value outside the modelled `ResourceType` set is the one
        // refusal Config does not state as a clause at all: it answers its own fixed
        // sentence ([`UNSUPPORTED_RESOURCE_TYPE_MESSAGE`]). The code stays
        // `ValidationException` (HTTP 400) — what the framework would have answered —
        // so only the wording changes.
        //
        // An authentication refusal is not an input-constraint failure and keeps
        // the framework's wording.
        //
        // [`WithSubmittedValues`] answers a refusal of a MODELLED operation before the
        // walk reaches here, with the same code and through this same renderer — and with
        // the clause's value quoted as the caller submitted it, which this seam cannot do
        // because it is handed no request. This body therefore still words a refusal
        // raised outside that path, and the two cannot drift: both render through
        // [`constraint_envelope`].
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                // Neither the request nor the operation's input shape is available here,
                // so a constraint one of a list's elements broke keeps the framework's own
                // per-element clause: see [`constraint_envelope`].
                message: constraint_envelope(violations, &HashMap::new(), None)?,
            }),
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

#[cfg(test)]
mod tests {
    //! The three renderings this file owns, each over a table spanning the class
    //! rather than the one recorded case. The end-to-end wording is pinned on the
    //! wire in `tests/all/error_message_rules.rs`.

    use super::*;

    /// The message this file states for `violations` at the seam that holds NEITHER the
    /// request nor the operation's input shape — [`Service::override_refusal`]'s — which
    /// is every clause this module owns except the one grouped at a collection member
    /// (pinned in `a_list_elements_constraint_is_stated_at_the_list_member`).
    fn without_the_request(violations: &[Violation]) -> Option<String> {
        constraint_envelope(violations, &HashMap::new(), None)
    }

    /// A `@pattern` loses the whole-value anchor PAIR and nothing else.
    #[test]
    fn a_pattern_is_advertised_without_its_whole_value_anchors() {
        // (case, the pattern the model declares, the expression the service states).
        // The first three are this model's own, from
        // `smithy_query(query="shape", shape="ServicePrincipal"|"AccountId"|"QueryName")`.
        let rows: [(&str, &str, &str); 9] = [
            ("the modelled service principal", r"^[\w+=,.@-]+$", r"[\w+=,.@-]+"),
            ("the modelled account id", r"^\d{12}$", r"\d{12}"),
            ("the modelled query name", "^[a-zA-Z0-9-_]+$", "[a-zA-Z0-9-_]+"),
            // `DeleteConfigRule$ConfigRuleName` declares a pattern with no anchor at
            // all, which is emitted as the model spells it.
            ("no anchor at all", r"\S", r"\S"),
            ("anchored at the start only", "^arn:aws:", "^arn:aws:"),
            ("anchored at the end only", "[0-9]+$", "[0-9]+$"),
            ("an escaped trailing dollar", r"^[a-z]+\$$", r"[a-z]+\$"),
            ("a negated character class", "^[^/]+$", "[^/]+"),
            ("an empty expression between anchors", "^$", ""),
        ];

        for (case, declared, expected) in rows {
            let actual = unanchored(declared);
            assert_eq!(
                actual, expected,
                "case {case:?} ({declared}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A member inside a wrapper structure is named by the name the MODEL declares it
    /// with — whichever casing that is — on the inputs Config validates in its own code, and
    /// a path that names no such member, or one of an input the BOUNDARY validates, is left
    /// to the framework's own request path.
    #[test]
    fn a_wrapped_member_is_named_as_the_model_declares_it() {
        // (case, the input the request names, the path the walk built, the name the service
        // states or None to keep the framework's path). Sources:
        // `smithy_query(query="shape",
        // shape="StoredQuery"|"ConfigurationRecorder"|"DeliveryChannel"|"ConfigRule")`.
        let put_stored_query = crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA;
        let rows: [(&str, &'static ::aws_smithy_schema::Schema, &str, Option<&str>); 10] = [
            (
                "StoredQuery's UpperCamel member",
                put_stored_query,
                "storedQuery.queryName",
                Some("QueryName"),
            ),
            (
                "another StoredQuery member",
                put_stored_query,
                "storedQuery.queryId",
                Some("QueryId"),
            ),
            (
                "a StoredQuery member with no acronym",
                put_stored_query,
                "storedQuery.expression",
                Some("Expression"),
            ),
            (
                "a member the input carries directly",
                put_stored_query,
                "servicePrincipal",
                None,
            ),
            (
                "a path through a collection",
                put_stored_query,
                "tags.1.member.key",
                None,
            ),
            (
                "a wrapper no listed shape names",
                put_stored_query,
                "notAShape.someMember",
                None,
            ),
            // The boundary validates these inputs, so their nested members keep the request
            // path it reports them at.
            (
                "a ConfigRule member of a write the boundary validates",
                crate::ops::types::PUT_CONFIG_RULE_INPUT_SCHEMA,
                "configRule.configRuleName",
                None,
            ),
            (
                "a ConfigurationRecorder member",
                crate::ops::types::PUT_CONFIGURATION_RECORDER_INPUT_SCHEMA,
                "configurationRecorder.name",
                None,
            ),
            (
                "a member declared with an acronym",
                crate::ops::types::PUT_CONFIGURATION_RECORDER_INPUT_SCHEMA,
                "configurationRecorder.roleARN",
                None,
            ),
            (
                "a DeliveryChannel member",
                crate::ops::types::PUT_DELIVERY_CHANNEL_INPUT_SCHEMA,
                "deliveryChannel.s3BucketName",
                None,
            ),
        ];

        for (case, input, violation_path, expected) in rows {
            let actual = wrapped_member(violation_path, Some(input));
            assert_eq!(
                actual, expected,
                "case {case:?} ({violation_path}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Every row of [`STRUCTURE_ELEMENT_LISTS`] names a member its operation's input
    /// really declares, so a member renamed upstream cannot silently take the rendering
    /// with it.
    #[test]
    fn every_structure_element_list_names_a_member_of_its_input() {
        for (input, member, element) in STRUCTURE_ELEMENT_LISTS {
            let declared = input.members().iter().any(|declared| {
                declared
                    .member_name()
                    .is_some_and(|name| path::member(name) == *member)
            });
            assert!(
                declared,
                "case {member:?} of {:?}: the input must declare the member a clause names",
                input.shape_id().shape_name()
            );
            assert!(
                !element.shape_id().shape_name().is_empty(),
                "case {member:?}: the element shape must name a class"
            );
        }
    }

    /// A clause stated at a list member quotes the list the request carried, printed
    /// element by element, and never the walk's own count summary.
    #[test]
    fn a_list_clause_prints_the_submitted_list_element_by_element() {
        // Rows differ along what the rule generalises over: which operation and member
        // the list sits at (and so which class its elements print as), how many elements
        // were submitted, and the bound they broke.
        let rows: [(&str, &'static ::aws_smithy_schema::Schema, &str, ViolationKind, usize, &str); 5] = [
            (
                "one past the aggregate batch maximum",
                crate::ops::types::BATCH_GET_AGGREGATE_RESOURCE_CONFIG_INPUT_SCHEMA,
                "resourceIdentifiers",
                ViolationKind::MaxLength(100),
                101,
                "AggregateResourceIdentifier",
            ),
            (
                "far past the aggregate batch maximum",
                crate::ops::types::BATCH_GET_AGGREGATE_RESOURCE_CONFIG_INPUT_SCHEMA,
                "resourceIdentifiers",
                ViolationKind::MaxLength(100),
                250,
                "AggregateResourceIdentifier",
            ),
            (
                "an empty batch, under the minimum",
                crate::ops::types::BATCH_GET_RESOURCE_CONFIG_INPUT_SCHEMA,
                "resourceKeys",
                ViolationKind::MinLength(1),
                0,
                "ResourceKey",
            ),
            (
                "one past the remediation-configuration maximum",
                crate::ops::types::PUT_REMEDIATION_CONFIGURATIONS_INPUT_SCHEMA,
                "remediationConfigurations",
                ViolationKind::MaxLength(25),
                26,
                "RemediationConfiguration",
            ),
            (
                "one past the tag maximum",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                "tags",
                ViolationKind::MaxLength(50),
                51,
                "Tag",
            ),
        ];

        for (case, input, member, kind, submitted, class) in rows {
            let found = Violation {
                path: member.to_string(),
                kind,
                value: Some(format!("{submitted} items")),
                sensitive: false,
            };
            let stated = quoting_the_submitted_list(found.clone(), input, &HashMap::new());
            let value = stated
                .value
                .unwrap_or_else(|| panic!("case {case:?}: expected the list to be quoted"));
            let inside = value
                .strip_prefix('[')
                .and_then(|open| open.strip_suffix(']'))
                .unwrap_or_else(|| panic!("case {case:?}: a list prints in brackets, got {value:?}"));
            let printed: Vec<&str> = if inside.is_empty() {
                Vec::new()
            } else {
                inside.split(", ").collect()
            };
            assert_eq!(
                printed.len(),
                submitted,
                "case {case:?}: expected one entry per submitted element, got {value:?}"
            );
            let expected_class = format!("{SERVICE_OBJECT_PACKAGE}.{class}@");
            for entry in &printed {
                assert!(
                    entry.starts_with(&expected_class)
                        && entry[expected_class.len()..]
                            .chars()
                            .all(|character| character.is_ascii_hexdigit())
                        && entry.len() > expected_class.len(),
                    "case {case:?}: expected each element printed as \
                     {expected_class}<identity>, got {entry:?}"
                );
            }
        }

        // What keeps the framework's own text: a value that is already the caller's own
        // bytes, a clause that is not about a length, a member no list of structures
        // sits at, and a list longer than one clause prints.
        let kept: [(&str, &'static ::aws_smithy_schema::Schema, Violation); 4] = [
            (
                "a scalar value",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                Violation {
                    path: "resourceArn".to_string(),
                    kind: ViolationKind::MaxLength(1000),
                    value: Some("arn:aws:config:us-east-1:000000000000:config-rule/r".to_string()),
                    sensitive: false,
                },
            ),
            (
                "a clause that is not about a length",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                Violation {
                    path: "tags".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
            ),
            (
                "a member no list of structures sits at",
                crate::ops::types::ASSOCIATE_RESOURCE_TYPES_INPUT_SCHEMA,
                Violation {
                    path: "resourceTypes".to_string(),
                    kind: ViolationKind::MaxLength(100),
                    value: Some("101 items".to_string()),
                    sensitive: false,
                },
            ),
            (
                "a list longer than one clause prints",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                Violation {
                    path: "tags".to_string(),
                    kind: ViolationKind::MaxLength(50),
                    value: Some(format!("{} items", MAX_PRINTED_ELEMENTS + 1)),
                    sensitive: false,
                },
            ),
        ];

        for (case, input, found) in kept {
            let stated = quoting_the_submitted_list(found.clone(), input, &HashMap::new());
            assert_eq!(
                stated.value, found.value,
                "case {case:?}: expected the framework's own value to stand, got {:?}",
                stated.value
            );
        }

        // A list the request carried EMPTY is quoted as the empty list, whatever its
        // element shape, and one the collecting walk rendered is quoted as that walk read
        // it — both of which are the list the caller sent, where the walk's own summary of
        // its size is not.
        let quoted: [(&str, &'static ::aws_smithy_schema::Schema, Violation, &str, &str); 3] = [
            (
                "an empty list of structures",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                Violation {
                    path: "tags".to_string(),
                    kind: ViolationKind::MinLength(1),
                    value: Some("0 items".to_string()),
                    sensitive: false,
                },
                "",
                "[]",
            ),
            (
                "an empty list of names",
                crate::ops::types::GET_CONFORMANCE_PACK_COMPLIANCE_SUMMARY_INPUT_SCHEMA,
                Violation {
                    path: "conformancePackNames".to_string(),
                    kind: ViolationKind::MinLength(1),
                    value: Some("0 items".to_string()),
                    sensitive: false,
                },
                "",
                "[]",
            ),
            (
                "a list of names the walk rendered",
                crate::ops::types::GET_CONFORMANCE_PACK_COMPLIANCE_SUMMARY_INPUT_SCHEMA,
                Violation {
                    path: "conformancePackNames".to_string(),
                    kind: ViolationKind::MaxLength(5),
                    value: Some("6 items".to_string()),
                    sensitive: false,
                },
                "[a, b, c, d, e, f]",
                "[a, b, c, d, e, f]",
            ),
        ];

        for (case, input, found, rendered, expected) in quoted {
            let mut lists: HashMap<String, String> = HashMap::new();
            if !rendered.is_empty() {
                lists.insert(found.path.clone(), rendered.to_string());
            }
            let stated = quoting_the_submitted_list(found.clone(), input, &lists);
            assert_eq!(
                stated.value.as_deref(),
                Some(expected),
                "case {case:?}: expected the list the caller sent quoted as {expected:?}, got \
                 {:?}",
                stated.value
            );
        }
    }

    /// Every constraint class the framework can report is stated with this service's
    /// subject, path and requirement.
    #[test]
    fn a_violation_is_stated_the_way_config_states_it() {
        // (case, the violation the walk found, the message the service answers). Every row
        // is stated at the seam that holds no input shape, which is where a refusal raised
        // outside an operation's own run is worded; the rendering a member of an input
        // Config validates itself gets is pinned in
        // `a_wrapped_member_is_stated_under_its_own_validator`.
        let rows: [(&str, Violation, &str); 5] = [
            (
                "a withheld member's pattern",
                Violation {
                    path: "servicePrincipal".to_string(),
                    kind: ViolationKind::Pattern(r"^[\w+=,.@-]+$".to_string()),
                    value: Some("not a valid principal!!".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value at 'servicePrincipal' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 [\\w+=,.@-]+",
            ),
            (
                "a top-level member's pattern",
                Violation {
                    path: "requesterAccountId".to_string(),
                    kind: ViolationKind::Pattern(r"^\d{12}$".to_string()),
                    value: Some("not-an-acct1".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value 'not-an-acct1' at \
                 'requesterAccountId' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: \\d{12}",
            ),
            (
                "an absent required member",
                Violation {
                    path: "requesterAwsRegion".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                "1 validation error detected: Value null at 'requesterAwsRegion' failed \
                 to satisfy constraint: Member must not be null",
            ),
            (
                "an absent withheld member",
                Violation {
                    path: "servicePrincipal".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                "1 validation error detected: Value null at 'servicePrincipal' failed to \
                 satisfy constraint: Member must not be null",
            ),
            (
                // THE REFUSAL SEAM's rendering: it is handed the violations alone, so
                // the list a collection clause is about cannot be printed there and the
                // walk's own summary of its size stands. The clause that quotes the
                // submitted list is stated where the request is still readable
                // ([`quoting_the_submitted_list`]).
                "a length bound on a collection",
                Violation {
                    path: "tags".to_string(),
                    kind: ViolationKind::MaxLength(50),
                    value: Some("51 items".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value '51 items' at 'tags' failed to \
                 satisfy constraint: Member must have length less than or equal to 50",
            ),
        ];

        for (case, found, expected) in rows {
            let stated = without_the_request(std::slice::from_ref(&found))
                .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a member of an input Config validates in its OWN code is named by the name the
    /// model declares it with, and a member of every other input by the request path the
    /// boundary reports it at.
    ///
    /// The rows differ along which input the request names, which member of it broke a
    /// requirement, how deep in the request that member sits and which requirement it broke.
    #[test]
    fn a_wrapped_member_is_stated_under_its_own_validator() {
        let rows: [(&str, &'static ::aws_smithy_schema::Schema, Violation, &str); 4] = [
            (
                "a wrapped member's pattern, on an input Config validates itself",
                crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA,
                Violation {
                    path: "storedQuery.queryName".to_string(),
                    kind: ViolationKind::Pattern("^[a-zA-Z0-9-_]+$".to_string()),
                    value: Some("invalid query name".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value 'invalid query name' at 'QueryName' \
                 failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: ^[a-zA-Z0-9-_]+$",
            ),
            (
                "a length bound on that wrapped member",
                crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA,
                Violation {
                    path: "storedQuery.queryName".to_string(),
                    kind: ViolationKind::MaxLength(64),
                    value: Some("q".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value 'q' at 'QueryName' failed to satisfy \
                 constraint: Member must have length less than or equal to 64",
            ),
            (
                "a nested member of an input the boundary validates",
                crate::ops::types::PUT_CONFIG_RULE_INPUT_SCHEMA,
                Violation {
                    path: "configRule.maximumExecutionFrequency".to_string(),
                    kind: ViolationKind::EnumValue(vec!["One_Hour".to_string()]),
                    value: Some("Hourly".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value 'Hourly' at \
                 'configRule.maximumExecutionFrequency' failed to satisfy constraint: \
                 Member must satisfy enum value set: [One_Hour]",
            ),
            (
                "a member nested two structures deep, on such an input",
                crate::ops::types::PUT_CONFIG_RULE_INPUT_SCHEMA,
                Violation {
                    path: "configRule.source.sourceIdentifier".to_string(),
                    kind: ViolationKind::MaxLength(256),
                    value: Some("s".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value 's' at \
                 'configRule.source.sourceIdentifier' failed to satisfy constraint: Member \
                 must have length less than or equal to 256",
            ),
        ];

        for (case, input, found, expected) in rows {
            let stated = constraint_envelope(
                std::slice::from_ref(&found),
                &HashMap::new(),
                Some(input),
            )
            .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// Several violations are joined in the plural envelope, in the order the walk
    /// found them.
    #[test]
    fn several_violations_are_joined_in_the_plural_envelope() {
        let found = [
            Violation {
                path: "storedQuery.queryName".to_string(),
                kind: ViolationKind::MinLength(1),
                value: Some(String::new()),
                sensitive: false,
            },
            Violation {
                path: "requesterAccountId".to_string(),
                kind: ViolationKind::Pattern(r"^\d{12}$".to_string()),
                value: Some("not-an-acct1".to_string()),
                sensitive: false,
            },
        ];
        let stated = constraint_envelope(
            &found,
            &HashMap::new(),
            Some(crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA),
        )
        .expect("two violations word a refusal");
        let expected = "2 validation errors detected: Value '' at 'QueryName' failed to \
                        satisfy constraint: Member must have length greater than or equal \
                        to 1; Value 'not-an-acct1' at 'requesterAccountId' failed to \
                        satisfy constraint: Member must satisfy regular expression \
                        pattern: \\d{12}";
        assert_eq!(
            stated, expected,
            "case two violations: expected {expected:?}, got {stated:?}"
        );
    }

    /// An account id of any length but twelve broke the length its twelve digits fix as
    /// well as the pattern, and the refusal states a clause for each.
    #[test]
    fn an_account_ids_broken_length_is_stated_beside_its_pattern() {
        // (case, the violation the walk found, the message the service answers). The
        // rows differ along the submitted value's LENGTH — past twelve, under twelve,
        // exactly twelve — and along the position the member sits at.
        let account_id_pattern = ViolationKind::Pattern(ACCOUNT_ID_PATTERN.to_string());
        let rows: [(&str, Violation, &str); 5] = [
            (
                "longer than an account id",
                Violation {
                    path: "authorizedAccountId".to_string(),
                    kind: account_id_pattern.clone(),
                    value: Some("not-an-account-id".to_string()),
                    sensitive: false,
                },
                "2 validation errors detected: Value 'not-an-account-id' at \
                 'authorizedAccountId' failed to satisfy constraint: Member must have \
                 length less than or equal to 12; Value 'not-an-account-id' at \
                 'authorizedAccountId' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: \\d{12}",
            ),
            (
                "shorter than an account id",
                Violation {
                    path: "requesterAccountId".to_string(),
                    kind: account_id_pattern.clone(),
                    value: Some("12345".to_string()),
                    sensitive: false,
                },
                "2 validation errors detected: Value '12345' at 'requesterAccountId' \
                 failed to satisfy constraint: Member must have length greater than or \
                 equal to 12; Value '12345' at 'requesterAccountId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \\d{12}",
            ),
            (
                "the empty value",
                Violation {
                    path: "accountId".to_string(),
                    kind: account_id_pattern.clone(),
                    value: Some(String::new()),
                    sensitive: false,
                },
                "2 validation errors detected: Value '' at 'accountId' failed to satisfy \
                 constraint: Member must have length greater than or equal to 12; Value \
                 '' at 'accountId' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: \\d{12}",
            ),
            (
                // Twelve characters is the only length the pattern admits, so a value
                // of that length broke the pattern alone.
                "an account id's length, but not its digits",
                Violation {
                    path: "authorizedAccountId".to_string(),
                    kind: account_id_pattern.clone(),
                    value: Some("not-an-acct1".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value 'not-an-acct1' at \
                 'authorizedAccountId' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: \\d{12}",
            ),
            (
                // An element of a list keeps the framework's single clause HERE, where
                // neither the list the clause would quote nor the input shape its element
                // set is read off is available; the clause Config states at the list
                // member is pinned in
                // `a_list_elements_constraint_is_stated_at_the_list_member`.
                "an account id inside a list",
                Violation {
                    path: "accountAggregationSources.1.member.accountIds.1.member"
                        .to_string(),
                    kind: account_id_pattern,
                    value: Some("12345".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value '12345' at \
                 'accountAggregationSources.1.member.accountIds.1.member' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 \\d{12}",
            ),
        ];

        for (case, found, expected) in rows {
            let stated = without_the_request(std::slice::from_ref(&found))
                .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a constraint one of a LIST's ELEMENTS broke is stated ONCE at the list
    /// member — quoting the list the request carried and nesting the whole set an element
    /// has to satisfy — rather than once per offending element at an indexed position.
    ///
    /// The rows differ along what the rule generalises over: how many elements of the list
    /// offended (one, two of the same list), which list member it is and how deep in the
    /// input it sits, and whether the element shape's set is one constraint or several.
    #[test]
    fn a_list_elements_constraint_is_stated_at_the_list_member() {
        let account_id_pattern = ViolationKind::Pattern(ACCOUNT_ID_PATTERN.to_string());
        // The set an account id's twelve digits fix: the implied length bounds, then the
        // pattern the model declares, then the requirement that an element be present.
        let account_id_set = "Member must satisfy constraint: [Member must have length \
                              less than or equal to 12, Member must have length greater \
                              than or equal to 12, Member must satisfy regular expression \
                              pattern: \\d{12}, Member must not be null]";

        // One malformed id inside the first aggregation source.
        let collection = "accountAggregationSources.1.member.accountIds";
        let one = [Violation {
            path: format!("{collection}.1.member"),
            kind: account_id_pattern.clone(),
            value: Some("12345".to_string()),
            sensitive: false,
        }];
        // Two malformed ids in the SAME list: one clause, not two.
        let two = [
            one[0].clone(),
            Violation {
                path: format!("{collection}.2.member"),
                kind: account_id_pattern.clone(),
                value: Some("nope".to_string()),
                sensitive: false,
            },
        ];
        let rows: [(&str, &[Violation], &str, &str); 2] = [
            ("one malformed account id", &one, "[12345]", account_id_set),
            (
                "two malformed account ids in one list",
                &two,
                "[12345, nope]",
                account_id_set,
            ),
        ];

        for (case, found, quoted, set) in rows {
            let lists = HashMap::from([(collection.to_string(), quoted.to_string())]);
            let stated = constraint_envelope(
                found,
                &lists,
                Some(crate::ops::types::PUT_CONFIGURATION_AGGREGATOR_INPUT_SCHEMA),
            )
            .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            let expected = format!(
                "1 validation error detected: Value '{quoted}' at '{collection}' failed \
                 to satisfy constraint: {set}"
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }

        // A list whose rendering the collecting walk did not offer keeps the framework's
        // own per-element clause: a clause may never state a list the caller did not send.
        let stated = constraint_envelope(
            &one,
            &HashMap::new(),
            Some(crate::ops::types::PUT_CONFIGURATION_AGGREGATOR_INPUT_SCHEMA),
        )
        .expect("the element clause still words a refusal");
        assert!(
            stated.contains("accountIds.1.member"),
            "case \"a list the walk did not render\": expected the framework's own \
             per-element clause, got {stated:?}"
        );
    }

    /// A member whose `@pattern` is not the account-id shape's keeps its single clause,
    /// whatever its value's length: the implied bound belongs to that shape alone.
    #[test]
    fn another_shapes_pattern_states_one_clause_whatever_the_length() {
        // The patterns are this model's own, from `smithy_query(query="shape",
        // shape="ServicePrincipal"|"QueryName"|"QueryId")`.
        for (case, pattern, value) in [
            ("a long value", r"^[\w+=,.@-]+$", "not a valid principal!!"),
            ("a short value", "^[a-zA-Z0-9-_]+$", "a b"),
            ("a twelve-character value", r"^\S+$", "a b c d e f "),
        ] {
            let found = Violation {
                path: "queryId".to_string(),
                kind: ViolationKind::Pattern(pattern.to_string()),
                value: Some(value.to_string()),
                sensitive: false,
            };
            let stated = without_the_request(std::slice::from_ref(&found))
                .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            assert!(
                stated.starts_with("1 validation error detected: "),
                "case {case:?}: expected one clause, got {stated:?}"
            );
        }
    }

    /// The pattern this file keys the implied account-id length on is the one the MODEL
    /// declares for the members that carry an account id, read back off the generated
    /// schemas rather than trusted as a copy of it.
    #[test]
    fn the_account_id_pattern_is_the_one_the_model_declares() {
        use aws_smithy_schema_server::constraints::PatternTrait;

        // (case, the operation's input schema, the member that carries an account id).
        let rows: [(&str, &::aws_smithy_schema::Schema, &str); 3] = [
            (
                "PutAggregationAuthorization",
                crate::ops::types::PUT_AGGREGATION_AUTHORIZATION_INPUT_SCHEMA,
                "AuthorizedAccountId",
            ),
            (
                "DeleteAggregationAuthorization",
                crate::ops::types::DELETE_AGGREGATION_AUTHORIZATION_INPUT_SCHEMA,
                "AuthorizedAccountId",
            ),
            (
                "DeletePendingAggregationRequest",
                crate::ops::types::DELETE_PENDING_AGGREGATION_REQUEST_INPUT_SCHEMA,
                "RequesterAccountId",
            ),
        ];

        for (case, schema, member_name) in rows {
            let member = schema
                .members()
                .iter()
                .copied()
                .find(|member| member.member_name() == Some(member_name))
                .unwrap_or_else(|| panic!("case {case:?}: the model declares {member_name}"));
            let declared = member
                .traits()
                .and_then(|traits| traits.get(&PatternTrait::TRAIT_ID))
                .and_then(|declared| declared.as_any().downcast_ref::<PatternTrait>())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {member_name} declares a @pattern")
                });
            assert_eq!(
                declared.regex, ACCOUNT_ID_PATTERN,
                "case {case:?}: expected the account-id pattern {ACCOUNT_ID_PATTERN:?}, \
                 got {:?}",
                declared.regex
            );
        }
    }

    /// A value outside the modelled `ResourceType` set is refused with Config's own
    /// fixed sentence wherever that member sits, and another shape's value set keeps
    /// the framework's clause.
    #[test]
    fn an_unsupported_resource_type_is_refused_with_configs_own_sentence() {
        let resource_types: Vec<String> = resource_type_values()
            .expect("the model declares the ResourceType value set")
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        assert!(
            resource_types.iter().any(|value| value == "AWS::S3::Bucket"),
            "the set read off the model carries Config's published types, got {} entries",
            resource_types.len()
        );

        // Every member the rule is reached through names the SAME set, so a member
        // renamed or retargeted upstream shows up here rather than silently taking the
        // rule with it.
        for (schema, member_name) in RESOURCE_TYPE_MEMBERS {
            let values = enum_values(schema, member_name).unwrap_or_else(|| {
                panic!(
                    "case {member_name:?} of {:?}: the model declares the member and its \
                     value set",
                    schema.shape_id().shape_name()
                )
            });
            assert!(
                values.iter().copied().eq(resource_types.iter().map(String::as_str)),
                "case {member_name:?} of {:?}: expected the same ResourceType set, got {} \
                 entries against {}",
                schema.shape_id().shape_name(),
                values.len(),
                resource_types.len()
            );
        }

        // Rows differ along WHERE the value sits and along the value sent: a member an
        // input carries directly, two positions of a resource-type list, and a
        // position inside a wrapper the input carries.
        let rows: [(&str, &str, &str); 4] = [
            (
                "a single resource-type member",
                "resourceType",
                "AWS::NotAReal::ResourceType",
            ),
            (
                "the first element of a list",
                "resourceTypes.1.member",
                "AWS::EC2::NotAThing",
            ),
            (
                "a later element of a list",
                "resourceTypes.3.member",
                "not-a-resource-type",
            ),
            (
                "a position inside a wrapper",
                "recordingGroup.resourceTypes.2.member",
                "",
            ),
        ];

        for (case, violation_path, value) in rows {
            let found = Violation {
                path: violation_path.to_string(),
                kind: ViolationKind::EnumValue(resource_types.clone()),
                value: Some(value.to_string()),
                sensitive: false,
            };
            let stated = without_the_request(std::slice::from_ref(&found))
                .unwrap_or_else(|| panic!("case {case:?}: expected a reworded refusal"));
            assert_eq!(
                stated, UNSUPPORTED_RESOURCE_TYPE_MESSAGE,
                "case {case:?}: expected {UNSUPPORTED_RESOURCE_TYPE_MESSAGE:?}, got \
                 {stated:?}"
            );
        }

        // Another shape's value set is still stated as a clause enumerating it: the
        // sentence above belongs to the resource-type shape alone. The values are listed
        // in the order this service lists that type ([`enum_value_sets`]), whichever order
        // they reached the violation in — here the two of
        // `smithy_query(query="shape", shape="ChronologicalOrder")`.
        let other = Violation {
            path: "chronologicalOrder".to_string(),
            kind: ViolationKind::EnumValue(vec!["Forward".to_string(), "Reverse".to_string()]),
            value: Some("Sideways".to_string()),
            sensitive: false,
        };
        let stated =
            without_the_request(std::slice::from_ref(&other)).expect("an enum states a clause");
        let expected = "1 validation error detected: Value 'Sideways' at \
                        'chronologicalOrder' failed to satisfy constraint: Member must \
                        satisfy enum value set: [Reverse, Forward]";
        assert_eq!(
            stated, expected,
            "case \"another shape's value set\": expected {expected:?}, got {stated:?}"
        );
    }

    /// Nothing to word is no refusal: a request that breaks no constraint is not
    /// answered here.
    #[test]
    fn no_violations_is_no_refusal() {
        let stated = without_the_request(&[]);
        assert!(
            stated.is_none(),
            "case no violations: expected None, got {stated:?}"
        );
    }

    /// This service's Smithy model, as it ships beside this crate. Read at test time
    /// rather than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-configservice-starlingdoveservice.json"
    );

    /// RULE applied to the whole surface: every operation the model declares is served
    /// through [`WithSubmittedValues`], under the same key the generated routing table is
    /// keyed by — so the value a clause quotes is the submitted one wherever a constraint
    /// is broken, not only on the operations a recording covered.
    ///
    /// The names come from the MODEL rather than from a second hand-written list, so an
    /// operation added to the model and not to `wrap_operations!` fails here instead of
    /// silently quoting a bounded rendering of a value in a refusal — and a key spelled
    /// differently from the generated table's fails here instead of silently never being
    /// reached by `override_operation`.
    #[test]
    fn every_modelled_operation_quotes_the_submitted_value() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert_eq!(
            operations.len(),
            102,
            "case the model's surface: expected this service's 102 operations, got {}",
            operations.len()
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape \
                 name; this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.with_submitted_values.get(operation).is_some(),
                "case {operation}: every modelled operation is served through \
                 WithSubmittedValues; this one is missing from wrap_operations!, so a \
                 constraint refusal of it quotes the framework's bounded rendering of a \
                 value instead of the value the caller submitted"
            );
        }
    }

    /// Every input [`SERVICE_VALIDATED_INPUTS`] names is an operation INPUT of this model,
    /// so a shape renamed or retargeted upstream cannot silently take the rule with it.
    #[test]
    fn every_service_validated_input_is_an_input_of_this_model() {
        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for input in SERVICE_VALIDATED_INPUTS {
            let shape = input.shape_id().shape_name();
            let operation = shape.strip_suffix("Request").unwrap_or_else(|| {
                panic!("case {shape:?}: an operation input of this model is named <Operation>Request")
            });
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {shape:?}: the model declares no operation {operation}, so this input \
                 no longer names one"
            );
            assert!(
                !input.members().is_empty(),
                "case {shape:?}: the input must declare the members a clause names"
            );
        }
    }

    /// A member of an input Config validates ITSELF is named as the model declares it,
    /// whatever casing the model used; every other member keeps the boundary's own path.
    #[test]
    fn a_member_config_validates_itself_is_named_as_the_model_declares_it() {
        // Rows differ along which self-validated input the request named, which of its
        // members the walk reported, and what kind of member it is (a page size, a list, a
        // name) — plus the controls: a nested path, an input the boundary validates, and
        // no input at all. Sources: `smithy_query(query="operation",
        // operation="ListStoredQueries,PutStoredQuery,GetStoredQuery,DeleteStoredQuery")`.
        let rows: [(&str, Option<&'static ::aws_smithy_schema::Schema>, &str, Option<&str>); 8] = [
            (
                "a stored-query listing's page size",
                Some(crate::ops::types::LIST_STORED_QUERIES_INPUT_SCHEMA),
                "maxResults",
                Some("MaxResults"),
            ),
            (
                "a stored-query listing's token",
                Some(crate::ops::types::LIST_STORED_QUERIES_INPUT_SCHEMA),
                "nextToken",
                Some("NextToken"),
            ),
            (
                "a stored-query write's tag list",
                Some(crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA),
                "tags",
                Some("Tags"),
            ),
            (
                "the name a stored-query read asks for",
                Some(crate::ops::types::GET_STORED_QUERY_INPUT_SCHEMA),
                "queryName",
                Some("QueryName"),
            ),
            (
                "the name a stored-query delete asks for",
                Some(crate::ops::types::DELETE_STORED_QUERY_INPUT_SCHEMA),
                "queryName",
                Some("QueryName"),
            ),
            (
                "a member no such input declares",
                Some(crate::ops::types::LIST_STORED_QUERIES_INPUT_SCHEMA),
                "notAMember",
                None,
            ),
            (
                "a path into the wrapper a stored-query write takes",
                Some(crate::ops::types::PUT_STORED_QUERY_INPUT_SCHEMA),
                "storedQuery.queryName",
                None,
            ),
            (
                "a tag list of an input the boundary validates",
                Some(crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA),
                "tags",
                None,
            ),
        ];

        for (case, input_schema, violation_path, expected) in rows {
            let actual = declared_member(violation_path, input_schema);
            assert_eq!(
                actual, expected,
                "case {case:?} ({violation_path}): expected {expected:?}, got {actual:?}"
            );
        }
        // The seam that is handed no input at all keeps the framework's path.
        let actual = declared_member("maxResults", None);
        assert_eq!(
            actual, None,
            "case \"no input shape at all\": expected None, got {actual:?}"
        );
    }

    /// The expression a clause advertises for a member carrying a Config RULE NAME is this
    /// service's own rendering of the `@pattern` that shape declares, and every other
    /// `@pattern` is the model's own.
    #[test]
    fn a_rule_names_clause_advertises_this_services_rendering_of_its_pattern() {
        // The expression advertised IS the model's own `@pattern` for that shape, in the
        // whole-value spelling AWS publishes for the member: the fragment the model carries,
        // between the two `.*` a whole-value match of it spells.
        assert_eq!(
            CONFIG_RULE_NAME_EXPRESSION,
            format!(".*{CONFIG_RULE_NAME_PATTERN}.*"),
            "case \"the published spelling\": expected the model's own fragment \
             {CONFIG_RULE_NAME_PATTERN:?} spelled as a whole-value match"
        );
        // Rows differ along the pattern the member declares: the rule-name shape's own,
        // and other patterns of this model — each of which keeps its own expression
        // (`smithy_query(query="shape",
        // shape="ConfigRuleName,AccountId,QueryName,TemplateS3Uri")`). The account-id row
        // sends a value of the length its digits fix, so its clause is the pattern alone
        // ([`implied_account_id_length`] states the other).
        let rows: [(&str, &str, &str, &str); 4] = [
            (
                "a member carrying a Config rule name",
                CONFIG_RULE_NAME_PATTERN,
                "a b",
                CONFIG_RULE_NAME_EXPRESSION,
            ),
            ("an account id", ACCOUNT_ID_PATTERN, "abcdefghijkl", r"\d{12}"),
            (
                "a stored query's name",
                "^[a-zA-Z0-9-_]+$",
                "a b",
                "[a-zA-Z0-9-_]+",
            ),
            ("a template location", "^s3://", "a b", "^s3://"),
        ];

        for (case, declared, value, expected) in rows {
            let violation = Violation {
                path: "configRuleName".to_string(),
                kind: ViolationKind::Pattern(declared.to_string()),
                value: Some(value.to_string()),
                sensitive: false,
            };
            let stated = without_the_request(&[violation]).unwrap_or_default();
            let expected = format!(
                "1 validation error detected: Value '{value}' at 'configRuleName'\
                 {CLAUSE_MARKER}Member must satisfy regular expression pattern: {expected}"
            );
            assert_eq!(
                stated, expected,
                "case {case:?} ({declared}): expected {expected:?}, got {stated:?}"
            );
        }
    }
}
