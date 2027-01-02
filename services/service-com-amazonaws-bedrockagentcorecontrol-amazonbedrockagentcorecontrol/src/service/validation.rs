// SPDX-License-Identifier: CC0-1.0

//! The WORDS of this service's input-constraint refusal: how the structured [`Violation`]s
//! the framework's boundary walk produces become the `message` the modelled
//! `ValidationException` (HTTP 400) carries.
//!
//! [`crate::service`] owns the SEAM — which request is validated, and how the violations
//! and the submitted values are collected — and this module owns the sentence, so the
//! clause rules live in one place instead of in each operation that trips them. WHAT is
//! enforced is always the model's: every violation handed to [`refusal`] comes from
//! `aws_smithy_schema_server::constraints`, which reads the `@length`, `@range`,
//! `@pattern`, `@enum` and `@uniqueItems` traits codegen captured off the model, and
//! nothing here accepts or refuses anything.
//!
//! The rules, each holding for every constrained member of every operation rather than for
//! the members one report happened to cite:
//!
//! 1. the envelope is AWS's `N validation error(s) detected: ` over one clause per failing
//!    (member, requirement), joined with `; ` ([`envelope`]). The MEMBERS are stated in the
//!    order the validating walk found them, and the clauses about ONE member in the order the
//!    BACKEND serving the operation states a member's broken rules ([`stated_order`]), which
//!    is read off the RESOURCE the operation addresses — the literal segments of its modelled
//!    `@http` URI ([`resource_path`]), one segment deeper than the family rule 5's echo policy
//!    and rule 6's form are read off, because a family can front more than one backend.
//!    Every resource but the listed ones states its `@length` FLOOR, then the `@pattern` the
//!    value had to match, then every other requirement — its `@length` ceiling included; the
//!    resources of [`LENGTH_BOUNDS_FIRST_RESOURCES`] state the `@length` bound a value broke,
//!    its CEILING as much as its floor, ahead of the expression. Both orders are the tree's
//!    shared ones (`service_common::validation_message::in_length_floor_first_order` and
//!    `in_length_bounds_first_order`), and only the ORDER is this rule: every clause is the
//!    same sentence wherever it is stated. The one clause that carries a member's WHOLE
//!    constraint set — rule 4's nested set, whose recorded form runs `@length` ceiling,
//!    `@length` floor, then `@pattern` ([`element_requirements`]) — states that set in its own
//!    recorded order;
//! 2. a clause names the member's dotted path and the requirement it failed. Whether it
//!    also quotes the VALUE the member held depends on which of this endpoint's backends
//!    serves the operation — rule 5;
//! 3. a reported `@pattern` is the expression WITHOUT the `^` / `$` anchors the model
//!    spells it with (`service_common::validation::unanchored`): the advertised constraint
//!    is the character grammar a value must satisfy, and a caller that lifts the expression
//!    out of the message to re-validate locally must get the expression the service
//!    publishes, not the model's way of making the match total. The check itself still uses
//!    the model's pattern as written: only the RENDERING drops them. The backend of
//!    [`policy_form::FAMILIES`] is the one exception — its recorded refusals publish the
//!    expression exactly as the model spells it, anchors and all
//!    ([`policy_form::requirement`]). The EXPRESSION itself is the one this endpoint
//!    publishes for the kind of value the member holds, which for a kind the shipped model's
//!    snapshot spells another way is an expression of its own ([`published_patterns`]) — the
//!    same reconciliation rule 7 makes for an enumerated set, and for the same reason;
//! 4. a violation on the ELEMENTS of a collection is reported against the COLLECTION MEMBER
//!    — no element position and no `member` step — with the ELEMENT SHAPE'S WHOLE
//!    CONSTRAINT SET nested inside `Member must satisfy constraint: [ … ]`
//!    ([`modelled_element_requirements`]). The set is the element's, not just the
//!    constraint that happened to fail: the clause tells a caller what every element of
//!    that member has to satisfy. That is why two bad elements of one list are ONE clause,
//!    while a member that broke two different rules still states both. A violation on the
//!    collection ITSELF (its own `@length`, its `@uniqueItems`) is not nested;
//! 5. the VALUE: a clause quotes the value the member held — except for a member the model
//!    marks `@sensitive`, whose value the validating walk withholds as it records the
//!    violation and which nothing here puts back, and except for an operation served
//!    by one of the backends listed in [`VALUE_LESS_FAMILIES`]; either way the clause states
//!    the member and the requirement alone ([`subject`]). The `@sensitive` half holds for
//!    every family, because it is the MODEL that says such a value is not to be returned;
//!    see that constant for the evidence that the FAMILY, not the member, decides the other
//!    half.
//! 6. the FORM: rules 1, 2 and 5 are the form most of this endpoint's backends state a
//!    refusal in. Two of them state a POINTER form instead — the member addressed as the
//!    JSON pointer that names it in the request, no value of the caller's at all, and a
//!    `@range` or `@length` violation stated as the WINDOW the model declares rather than
//!    the single bound the value fell outside ([`windows`]) — and those two differ from each
//!    other in the envelope and in one half of the clause: the family served by the backend
//!    listed in [`pointer_form::FAMILIES`] prefixes no violation count ([`pointer_form`]),
//!    while the families served by the one listed in [`policy_form::FAMILIES`] keep rule 1's
//!    count with a full stop after it and state the LENGTH a `@length` check counted in
//!    front of the member ([`policy_form`]). Which form an operation is worded in is read off
//!    the same modelled `@http` URI rule 5's policy is.
//! 7. the VALUE SET an enum clause enumerates is the one this endpoint PUBLISHES for the
//!    type, which for a type the shipped model's snapshot does not agree with is a set of
//!    its own, LISTED in the order this endpoint's own table of those values is walked
//!    rather than in the order the model declares them ([`published_value_sets`]). Only the
//!    sentence is reconciled: what ADMITS a value is still the model, walked by the
//!    framework.
//! 8. the value a clause quotes for a member the model types as `float` or `double` is
//!    written the way a service writes a floating-point value — with a fractional part or
//!    an exponent — rather than as the integer digits the framework's numeric rendering
//!    produces for a whole one ([`float_values`]). The REQUIREMENT's bound is rule 12's:
//!    only the submitted value is re-rendered here.
//!
//! Rule 4's constraint set is read off the MODEL, not off the refusal: the structured
//! refusal carries only the constraints that failed, so the ones a value satisfied would
//! otherwise be missing from the clause. Codegen attaches a collection member's element
//! constraints to that member's schema as an
//! [`ElementConstraintsTrait`](aws_smithy_schema_server::constraints::ElementConstraintsTrait),
//! which is why [`refusal`] takes the operation's input schema.
//!
//! 9. the FIELD LIST: the refusal of a [`policy_form::FAMILIES`] operation also carries the
//!    modelled `ValidationException.fieldList`, one entry per clause, naming the member by
//!    the same pointer its clause does and restating that clause as its own message. A
//!    [`Refused`] carries an error code and a message and nothing else, so the entries
//!    travel beside it ([`StatedRefusal`]) and the seam that renders the response writes
//!    them onto the rendered body ([`with_field_list`]). The entry names its member under
//!    `path`: that is the member the recorded refusals of that backend carry, while the
//!    snapshot of this endpoint's model declares `ValidationExceptionField` with `name`
//!    instead, and a client of the policy surface reads the one the wire carries. That
//!    backend's refusal is keyed by the FIELD rather than by the broken rule, which is what
//!    its recorded refusal of a member outside BOTH its `@length` window and its `@pattern`
//!    shows: one entry, one clause and a count of one, stating the first rule rule 1's order
//!    puts at that member — which for that recording, a value below its `@length` floor, is
//!    the window. Every other form states each broken rule of a member
//!    separately (rule 4);
//!
//! 10. the MEMBER PATH every form names its member by — rule 2's dotted path, and the
//!     pointer rules 6 and 9 build out of it — is the MODEL's own traversal from the
//!     operation's input to the offending member, so every segment of it is a member the
//!     request's shape really has. A path reported with a union crossed but not named is
//!     read back against this service's whole model ([`MODELLED_PATHS`], the tree's one
//!     statement of that rule): what a union's read does not name is the variant that makes
//!     the rest of the path resolve, and a path the model reads no way or more than one way
//!     is stated exactly as reported. Nothing else about the violation changes.
//!
//! 11. the COLLECTION a clause quotes is the one the request carried, element for element,
//!     wherever rule 5 quotes a value at all: a collection's own `@length` is checked AT the
//!     member, where the framework has no leaf to echo and stores the SIZE it counted
//!     (`51 items`), which is text no caller sent. The seam renders every collection of the
//!     request from the member positions the walk reached — a list of STRUCTURES included,
//!     each over the members its shape declares with an unset one as `null`, a map as its
//!     entries, a floating-point member as rule 8 writes one — and the clause states that
//!     rendering in place of the summary ([`quoting_the_collection`]). A collection the walk
//!     could not render in full keeps the summary, which is the fail-safe direction.
//!
//! 12. the BOUND a `@range` requirement states is the decimal the MODEL DECLARES for it, so a
//!     bound declared with a fractional part keeps it and one declared whole prints without
//!     one ([`range_bounds`]) — two members of this model state a numerically equal bound
//!     differently, and a compiled schema keeps no record of which. Only the bound's text
//!     moves; which values the walk refuses is still the model's.
//!
//! The status (400) and the error code ([`VALIDATION_EXCEPTION`]) are what the framework
//! already answers a constraint failure with on this `restJson1` service, and what every
//! operation of this service models for one; they are restated, not changed, because a
//! chosen [`Refused`] replaces the code and the message together and a client branches on
//! the code.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use aws_smithy_schema::{Schema, ShapeId, TraitMap};
use aws_smithy_schema_server::constraints::{
    self, ElementConstraintsTrait, EnumTrait, LengthTrait, PatternTrait, RangeTrait, Violation,
    ViolationKind,
};
use aws_smithy_runtime_api::http::Response as RtResponse;
use service_common::validation::{list_of_element, unanchored, SubmittedEcho};
use smithy_server_runtime::Refused;

mod float_values;
pub(super) mod pointer_form;
pub(super) mod policy_form;
mod published_patterns;
mod published_value_sets;
mod range_bounds;
mod windows;

/// The error code a constraint failure is named by: the shape
/// `com.amazonaws.bedrockagentcorecontrol#ValidationException`, which every operation of
/// this service declares and whose `@httpError` is 400 — and the code the framework's own
/// refusal channel picks for this `restJson1` service. Restated here because a chosen
/// [`Refused`] carries both halves.
pub(super) const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The first URI segment of every resource family whose backend states a constraint
/// refusal WITHOUT echoing the value the request carried.
///
/// WHY A FAMILY AND NOT A MEMBER: `bedrock-agentcore-control` is one endpoint in front of
/// several AgentCore services, one per resource family, and they do not word a refusal
/// alike. The recordings show the SAME violation — member path `name`, `@pattern`
/// `^[a-zA-Z][a-zA-Z0-9_]{0,47}$` — quoted with the value under `/browser-profiles` and
/// without it under `/memories`, so no rule over the member, its target shape or the
/// constraint it broke can produce both: what differs is which backend answered — as it
/// does for `maxResults`, whose `@range` refusal is recorded with the value under one
/// family and without it under another. The
/// family is read off the first segment of the `@http` URI the operation's own model
/// declares ([`echo_of`]), so every operation of a listed family is worded alike and an
/// operation added to one later needs no change here.
///
/// Attested, family by family, by the recorded refusals this wording was derived from:
/// `/memories` (`CreateMemory`), `/configuration-bundles`
/// (`CreateConfigurationBundle`), `/identities` (`CreateConsentPortal`,
/// `CreateWorkloadIdentity`, `UpdateWorkloadIdentity`), `/evaluators` (`ListEvaluators`),
/// `/online-evaluation-configs` (`ListOnlineEvaluationConfigs`), `/datasets`
/// (`UpdateDataset`, `UpdateDatasetExamples`, `DeleteDatasetExamples`) and
/// `/agent-insight-stores` (`ListAgentInsightStores`, `UpdateAgentInsightStore`). Every other
/// family echoes the value, which is equally attested: `/runtimes` (`CreateAgentRuntime`),
/// `/browser-profiles` (`ListBrowserProfiles`), `/payments` (`CreatePaymentManager`),
/// `/resourcepolicy` (`PutResourcePolicy`), and `/harnesses` + `/gateways` through this
/// crate's own suite.
///
/// A listed family suppresses the value for EVERY violation class, which those recordings
/// show too: the families added last state a `@range` bound (a page size past its
/// ceiling and one below its floor), a `@length` bound (an over-long description, an
/// empty `@length`-bounded list) and an `@enum` value set (a status outside the modelled
/// one) with the member and the requirement alone — so neither the
/// constraint class nor the kind of value the member holds decides, only which backend
/// answered.
pub(super) const VALUE_LESS_FAMILIES: &[&str] = &[
    "memories",
    "configuration-bundles",
    "identities",
    "evaluators",
    "online-evaluation-configs",
    "datasets",
    "agent-insight-stores",
];

/// This service's Smithy model: the one source for the shape graph a refusal's member path
/// is read against (rule 10).
///
/// Embedded from the copy this crate's build script writes out of that file: the model's
/// WIRE FACTS, without the entries nothing here reads, carried as one DEFLATE stream and
/// inflated on the first read rather than held expanded in this binary's read-only data.
static MODEL_JSON: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json.deflate"
    )));

/// The shape graph of [`MODEL_JSON`], which every member path a refusal names is read
/// against (rule 10), so a path states the traversal the model declares rather than the one
/// the read of an absent member could name.
static MODELLED_PATHS: LazyLock<service_common::member_path::ModelledPaths> =
    LazyLock::new(|| service_common::member_path::ModelledPaths::from_model(MODEL_JSON.as_str()));

/// The clause a collection states around its element shape's constraint set (rule 4).
const ELEMENT_SET_OPEN: &str = "Member must satisfy constraint: [";

/// The text that separates a clause's subject from its requirement.
const CLAUSE_MARKER: &str = "failed to satisfy constraint: ";

/// Whether the backend serving an operation states its refusals in the counted clause rules
/// 1, 2 and 5 state, or in one of the two pointer forms (rule 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// `N validation error(s) detected: ` over clauses naming a dotted member path.
    Counted,
    /// `validation error detected. ` over clauses naming a JSON pointer.
    Pointer,
    /// `N validation error(s) detected. ` over clauses naming a JSON pointer, with a
    /// `fieldList` beside them.
    Policy,
}

/// The clause form the operation whose input is `input_schema` is worded in (rule 6):
/// decided by the resource family the FIRST segment of that operation's modelled `@http` URI
/// names, the way rule 5's echo policy is.
fn form_of(input_schema: &Schema) -> Form {
    match family_of(input_schema) {
        Some(family) if pointer_form::FAMILIES.contains(&family) => Form::Pointer,
        Some(family) if policy_form::FAMILIES.contains(&family) => Form::Policy,
        _ => Form::Counted,
    }
}

/// The resource family an operation belongs to: the first segment of the `@http` URI its own
/// model declares, which is what both family-keyed rules (5 and 6) are read off.
///
/// `None` for an operation whose input schema carries no HTTP binding, or whose URI has no
/// first segment — which is in no listed family and so keeps the wording every other family
/// shows.
fn family_of(input_schema: &Schema) -> Option<&str> {
    input_schema
        .http()
        .map(|http| http.uri())
        .and_then(|uri| service_common::nth_path_segment(uri, 0))
}

/// Whether the backend serving an operation quotes the value a refused member held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Echo {
    /// The clause quotes the value as the caller submitted it.
    Submitted,
    /// The clause states the member and the requirement alone.
    Suppressed,
}

/// The echo policy for the operation whose input is `input_schema` (rule 5): decided by
/// the resource family the FIRST segment of that operation's modelled `@http` URI names.
///
/// An operation whose input schema carries no HTTP binding, or whose URI has no first
/// segment, is not in a listed family and so keeps the echo every other family shows.
pub(super) fn echo_of(input_schema: &Schema) -> Echo {
    match family_of(input_schema) {
        Some(family) if VALUE_LESS_FAMILIES.contains(&family) => Echo::Suppressed,
        _ => Echo::Submitted,
    }
}

/// The resource path of every backend that states the `@length` BOUND a value broke — its
/// CEILING as much as its floor — BEFORE the `@pattern` the same value broke.
///
/// WHY A RESOURCE AND NOT THE ENDPOINT: `bedrock-agentcore-control` fronts several AgentCore
/// services, and they do not word a refusal alike — which is already what rule 5's echo policy
/// ([`VALUE_LESS_FAMILIES`]) and rule 6's form ([`pointer_form::FAMILIES`],
/// [`policy_form::FAMILIES`]) are read off. The SAME situation — a value whose length breaks a
/// `@length` bound and whose shape the `@pattern` therefore rejects as well — is recorded BOTH
/// ways across those backends: a payments manager `name` past its ceiling of 48, a gateway RULE
/// id past its single admissible length and an agent runtime's `version` past its ceiling are
/// each stated as too long first and as outside the expression behind it, while a gateway RATE
/// LIMIT id and a query-bound branch name of the `/configuration-bundles` family are stated as
/// outside the EXPRESSION first and as too long behind it. So no rule over the member, its
/// target shape or the constraint it broke can produce both: what differs is which backend
/// answered.
///
/// WHY THE WHOLE RESOURCE PATH AND NOT THE FAMILY ALONE: the gateway's rules and its rate
/// limits sit under one family (`/gateways/{gatewayIdentifier}/rules/{ruleId}` and
/// `/gateways/{gatewayIdentifier}/rate-limits/{rateLimitId}`) and are recorded the two
/// different ways, so the backend a refusal came from is named by as much of the route as
/// names the RESOURCE — the literal segments of the operation's `@http` URI
/// ([`resource_path`]) — rather than by its first segment alone. An operation whose resource
/// path STARTS with a listed one is served by that backend, so a sub-resource added under a
/// listed resource later needs no entry of its own.
///
/// Every resource NOT listed states its `@length` FLOOR first and every other requirement
/// behind the expression: the floor is the one requirement a value can fail by carrying too
/// little for the expression to be read as a measure of it at all (the recorded refusal of an
/// empty `/identities` name, and the single-clause refusal rule 9's backend states for a value
/// below its window). The nested clause that carries a member's WHOLE set states that set in
/// an order of its own ([`element_requirements`]), which is the recorded form of that one
/// clause rather than of this list.
pub(super) const LENGTH_BOUNDS_FIRST_RESOURCES: &[&[&str]] =
    &[&["payments"], &["gateways", "rules"], &["runtimes"]];

/// The violations of one refusal in the order the backend serving it states them (rule 1),
/// through the tree's shared derivations of those orders.
///
/// The resource is read off the operation's own input schema. A refusal that reached no
/// operation, and so addresses no resource, keeps the order every resource but the listed
/// ones states.
fn stated_order<'a>(
    violations: &'a [Violation],
    input_schema: Option<&Schema>,
) -> Vec<&'a Violation> {
    if states_length_bounds_first(input_schema) {
        service_common::validation_message::in_length_bounds_first_order(violations)
    } else {
        service_common::validation_message::in_length_floor_first_order(violations)
    }
}

/// Whether the backend serving the operation whose input is `input_schema` states the
/// `@length` bound a value broke ahead of the `@pattern` it broke: whether the resource that
/// operation addresses is one of [`LENGTH_BOUNDS_FIRST_RESOURCES`], or sits under one.
fn states_length_bounds_first(input_schema: Option<&Schema>) -> bool {
    let addressed = input_schema.map(resource_path).unwrap_or_default();
    LENGTH_BOUNDS_FIRST_RESOURCES
        .iter()
        .any(|resource| addressed.starts_with(resource))
}

/// The RESOURCE an operation addresses: the literal segments of the `@http` URI its own model
/// declares, in order, with every `{label}` segment dropped — the part of the route that names
/// the resource rather than one instance of it.
///
/// Empty for an operation whose input schema carries no HTTP binding, which addresses no
/// resource this way and so is in no listed one.
fn resource_path(input_schema: &Schema) -> Vec<&str> {
    input_schema
        .http()
        .map(|http| http.uri())
        .map(|uri| {
            uri.split('/')
                .filter(|segment| !segment.is_empty() && !segment.starts_with('{'))
                .collect()
        })
        .unwrap_or_default()
}

/// This service's wording for the violations the framework found, or `None` when there is
/// nothing to word (no violations) or one of them is a class this module has no wording for
/// ([`ViolationKind`] is `#[non_exhaustive]`), which keeps the framework's own whole
/// message rather than inventing a sentence for it.
///
/// `input_schema` is the refused operation's own input shape, which rule 4 reads the
/// element constraint sets off; `None` (a refusal that reached no operation) falls back to
/// the constraints that actually failed. `lists` carries every list of scalar elements the
/// request held, keyed by the member path the walk reports that list at and already
/// rendered (`service_common::validation::refusing_violations_with_lists_and_echoes`) — the
/// value a clause states AT a list member, which no violation carries. `echoes` carries how
/// a clause can state each violation's own value, in the order `violations` are in — what a
/// clause stating the LENGTH a `@length` check counted measures (rule 6).
pub(super) fn refusal(
    violations: &[Violation],
    input_schema: Option<&Schema>,
    echo: Echo,
    lists: &HashMap<String, String>,
    echoes: &[SubmittedEcho],
) -> Option<StatedRefusal> {
    let stated = stated(violations, input_schema, echo, lists, echoes)?;
    Some(StatedRefusal {
        refused: Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message: stated.message,
        },
        fields: stated.fields,
    })
}

/// How this service states one refusal: the code and the message a [`Refused`] carries, and
/// the `fieldList` entries the form that states it carries BESIDE one (rule 9) — empty for
/// every form that carries none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StatedRefusal {
    pub(super) refused: Refused,
    pub(super) fields: Vec<StatedField>,
}

/// One `ValidationException.fieldList` entry: the member a clause is about, and that clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StatedField {
    /// The member, as the pointer that names it in the request.
    pub(super) path: String,
    /// The clause stated about it, as the message the entry carries.
    pub(super) message: String,
}

/// `resp`, the refusal a renderer answered this request with, carrying `fields` as its
/// `ValidationException.fieldList` (rule 9).
///
/// The framework's refusal renderer writes an error code and a message and nothing else
/// ([`Refused`]), so the list is written onto the body it rendered rather than beside it —
/// through the tree's one writer of a member that renderer has no channel for
/// ([`service_common::error_detail_member::with_error_body_list_member`]), so the status, the
/// `content-type`, the `x-amzn-errortype` header, the `__type` discriminator, the message and
/// the advertised length all stay where they are owned. Nothing is written when there are no
/// entries, when the body is not one this service's model declares the member on, or when it
/// already carries a list — a body a HANDLER serialized states its own.
pub(super) fn with_field_list(resp: RtResponse, fields: &[StatedField]) -> RtResponse {
    let entries: Vec<[(&str, &str); 2]> = fields
        .iter()
        .map(|field| {
            [
                (FIELD_PATH_MEMBER, field.path.as_str()),
                (FIELD_MESSAGE_MEMBER, field.message.as_str()),
            ]
        })
        .collect();
    let entries: Vec<&[(&str, &str)]> = entries.iter().map(|entry| &entry[..]).collect();
    service_common::error_detail_member::with_error_body_list_member(
        resp,
        FIELD_LIST_SHAPES,
        FIELD_LIST_MEMBER,
        &entries,
    )
}

/// The error shapes of this model that declare [`FIELD_LIST_MEMBER`] — the precondition the
/// shared writer states, and what keeps the list off any other error body this service
/// renders.
const FIELD_LIST_SHAPES: &[&str] = &[VALIDATION_EXCEPTION];

/// The member `ValidationException` carries its per-field list in
/// (`smithy_query(query="shape",shape="ValidationException")`).
const FIELD_LIST_MEMBER: &str = "fieldList";

/// The member one entry of that list names its field by, as the recorded refusals of the
/// policy backend spell it (rule 9).
const FIELD_PATH_MEMBER: &str = "path";

/// The member one entry of that list carries its clause in
/// (`smithy_query(query="shape",shape="ValidationExceptionField")`).
const FIELD_MESSAGE_MEMBER: &str = "message";

/// This service's wording for a constraint violation a HANDLER found, as the `message` of
/// the modelled `ValidationException` it answers with.
///
/// The boundary walk reaches every constraint codegen captured on an operation's input
/// members, but not one the model declares inside a UNION: that member is validated by the
/// handler, which words its refusal HERE rather than spelling a second clause of its own —
/// so rules 1, 3 and 5 hold for a handler-enforced constraint exactly as they do for a
/// boundary-enforced one, and one service cannot word the same violation two ways.
///
/// `input_schema` is the enforcing operation's own input shape, which rule 5's echo policy
/// is read off. `None` when the violation's class has no wording here, which the caller
/// answers with its own sentence rather than an empty message.
pub(crate) fn handler_refusal_message(
    violations: &[Violation],
    input_schema: &'static Schema,
) -> Option<String> {
    message(
        violations,
        Some(input_schema),
        echo_of(input_schema),
        // A handler enforces a constraint on ONE member it read off the request, so there
        // is no collection whose rendered value a clause would have to state (rule 4).
        &HashMap::new(),
    )
}

/// The `message` alone for a set of violations, for a caller that states the rest of the
/// refusal itself ([`handler_refusal_message`] and this module's own tests).
fn message(
    violations: &[Violation],
    input_schema: Option<&Schema>,
    echo: Echo,
    lists: &HashMap<String, String>,
) -> Option<String> {
    stated(violations, input_schema, echo, lists, &[]).map(|stated| stated.message)
}

/// What one refusal states: the message, and the `fieldList` entries the serving backend's
/// form carries beside it (rule 9).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stated {
    message: String,
    fields: Vec<StatedField>,
}

/// The `message` for a set of violations — one clause per failing (member, requirement) in
/// the order rule 1 states them, inside the envelope the serving backend states (rule 6) —
/// and the per-field entries that backend's refusal carries.
fn stated(
    violations: &[Violation],
    input_schema: Option<&Schema>,
    echo: Echo,
    lists: &HashMap<String, String>,
    echoes: &[SubmittedEcho],
) -> Option<Stated> {
    if violations.is_empty() {
        return None;
    }
    // How a clause can state the value each violation is about, keyed by the member it is
    // about: the walk hands the echoes over in ITS order, which rule 1's order below is not,
    // and a member's submitted value is one value however many of that member's rules it
    // broke — so the pairing that survives a re-ordering is the member's, not a position's.
    // The FIRST echo reported at a member is the one kept, so the pairing is the walk's own
    // rather than whichever violation of that member happened to come last.
    let mut echo_at: HashMap<&str, &SubmittedEcho> = HashMap::with_capacity(violations.len());
    for (violation, echo) in violations.iter().zip(echoes) {
        echo_at.entry(violation.path.as_str()).or_insert(echo);
    }
    // Rules 3, 7, 8 and 12: the expression a `@pattern` clause names and the values an enum
    // clause enumerates are the ones this endpoint publishes for the type, a
    // floating-point member's submitted value is written the way this service writes one,
    // and a `@range` bound is stated as the model declares it — all before anything is read
    // off the violations, so the
    // clauses and the element sets below are built from one statement of each rather than
    // from two.
    let violations: Vec<Violation> = violations
        .iter()
        .map(published_value_sets::enumerated)
        .map(|violation| published_patterns::restated(&violation))
        .map(|violation| float_values::restated(&violation))
        .map(|violation| range_bounds::restated(&violation))
        .map(|violation| quoting_the_collection(violation, lists))
        .collect();
    // Rule 1's ORDER, taken before the clauses are built so the element sets, the clauses
    // and the per-field entries are all stated in it: the members where the walk found them,
    // and one member's broken rules in the order the backend serving this operation states
    // them.
    let violations: Vec<Violation> = stated_order(&violations, input_schema)
        .into_iter()
        .cloned()
        .collect();
    let violations = violations.as_slice();
    // Rule 6: the form is the serving backend's, read off the operation's own input schema.
    // A refusal that reached no operation (`None`) is worded the way every family but one
    // words it, which is the conservative choice where the backend is unknown.
    let form = input_schema.map_or(Form::Counted, form_of);
    // Resolved once per collection member, before the clauses are built: the set a clause
    // states is the element shape's whole set, and reading it per violation would resolve
    // it once per failing ELEMENT — a count the caller chooses.
    let element_sets = element_sets(violations, input_schema)?;
    let mut stated: HashSet<(String, String)> = HashSet::new();
    let mut clauses: Vec<String> = Vec::new();
    let mut fields: Vec<StatedField> = Vec::new();
    for violation in violations {
        let element = list_of_element(&violation.path);
        // The path the WALK reported, which is what the sets and renderings collected per
        // member above are keyed by, and the path the MODEL traverses to that member
        // (rule 10), which is what every clause and every field entry below names.
        let reported = element.unwrap_or(violation.path.as_str());
        let modelled = MODELLED_PATHS.modelled(reported);
        let path = modelled.as_str();
        let requirement = match (element, form) {
            // Built from these same violations, so a collection named by one of them is
            // always in the map.
            (Some(_), _) => nested(element_sets.get(reported)?),
            (None, Form::Counted) => requirement_of(&violation.kind)?,
            (None, Form::Pointer) => pointer_form::requirement(path, &violation.kind)?,
            (None, Form::Policy) => policy_form::requirement(path, &violation.kind)?,
        };
        if !stated.insert(stated_key(form, path, &requirement)) {
            continue;
        }
        let clause = match form {
            Form::Counted => {
                let subject = subject(echo, violation, element.and_then(|list| lists.get(list)));
                format!("{subject} at '{path}' {CLAUSE_MARKER}{requirement}")
            }
            Form::Pointer => pointer_form::clause(path, &requirement),
            Form::Policy => policy_form::clause(
                path,
                &requirement,
                // A clause stated at a COLLECTION because one of its ELEMENTS failed is
                // about the collection, whose own length nothing here counted: the length
                // an element's value measures is not the one that clause is about.
                element.map_or_else(
                    || {
                        policy_form::stated_length(
                            violation,
                            echo_at
                                .get(violation.path.as_str())
                                .copied()
                                .unwrap_or(&SubmittedEcho::Unrendered),
                        )
                    },
                    |_| None,
                ),
            ),
        };
        if form == Form::Policy {
            fields.push(StatedField {
                path: policy_form::pointer(path),
                message: clause.clone(),
            });
        }
        clauses.push(clause);
    }
    let message = match form {
        Form::Counted => envelope(&clauses),
        Form::Pointer => pointer_form::envelope(&clauses),
        Form::Policy => policy_form::envelope(&clauses),
    }?;
    Some(Stated { message, fields })
}

/// What a clause is kept apart by, so a refusal states each one once: the member and the
/// requirement for every form but the policy backend's, whose refusal is keyed by the FIELD
/// alone (rule 9) — a member that broke several rules states the first one rule 1's order
/// puts at it and nothing after.
fn stated_key(form: Form, path: &str, requirement: &str) -> (String, String) {
    match form {
        // No requirement is ever empty, so this cannot collide with a stated one.
        Form::Policy => (path.to_string(), String::new()),
        Form::Counted | Form::Pointer => (path.to_string(), requirement.to_string()),
    }
}

/// `violation` with the value half of its clause stated as the COLLECTION the caller
/// submitted, where the framework's walk stored its own summary of one (rule 11).
///
/// A collection's own `@length` is checked AT the member, where the walk has no leaf of its
/// own to echo and stores the SIZE it counted (`51 items`) — text no caller sent. `lists`
/// carries how each collection of the request renders, keyed by the member path the walk
/// reports it at, so the clause states the value that member held. Only that one clause is
/// touched, and only when both halves agree it is about a collection: the reading of the
/// summary and the restoring rule are the tree's shared ones
/// ([`service_common::validation_message::quoting_the_submitted_collection`]), so a clause
/// this service states at a collection and one another service states cannot drift apart.
fn quoting_the_collection(violation: Violation, lists: &HashMap<String, String>) -> Violation {
    let Some(rendered) = lists.get(&violation.path) else {
        return violation;
    };
    service_common::validation_message::quoting_the_submitted_collection(
        violation,
        SubmittedEcho::Rendered(rendered.clone()),
    )
}

/// AWS's envelope over the clauses of one refusal: `1 validation error detected: <clause>`
/// for one, `N validation errors detected: <clause>; <clause>` for several.
///
/// The wording is `aws_smithy_schema_server::constraints::envelope`'s, which cannot be
/// CALLED here: it renders each clause from a [`Violation`], and rule 4's nested
/// requirement is not a [`ViolationKind`] any violation can carry. The two must stay
/// identical, which [`tests::the_envelope_is_the_frameworks_own`] pins against that
/// function itself.
fn envelope(clauses: &[String]) -> Option<String> {
    match clauses.len() {
        0 => None,
        1 => Some(format!("1 validation error detected: {}", clauses[0])),
        n => Some(format!(
            "{n} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// The element constraint set each collection member named by a violation states (rule 4),
/// keyed by that member's path.
///
/// The MODEL's set when the member declares one, and otherwise the constraints these
/// violations show its elements actually broke — which is what is known to be true of the
/// request, where a guessed set would not be. `None` when one of those constraints is a
/// class this module has no wording for, which declines the whole refusal.
fn element_sets(
    violations: &[Violation],
    input_schema: Option<&Schema>,
) -> Option<HashMap<String, Vec<String>>> {
    let mut broken: HashMap<String, Vec<String>> = HashMap::new();
    for violation in violations {
        let Some(list) = list_of_element(&violation.path) else {
            continue;
        };
        let requirement = requirement_of(&violation.kind)?;
        let failing = broken.entry(list.to_string()).or_default();
        if !failing.contains(&requirement) {
            failing.push(requirement);
        }
    }
    Some(
        broken
            .into_iter()
            .map(|(list, failing)| {
                let modelled = input_schema
                    .and_then(|schema| modelled_element_requirements(schema, &list))
                    .unwrap_or(failing);
                (list, modelled)
            })
            .collect(),
    )
}

/// `requirements` as a collection clause states them: the set, comma-separated, inside
/// rule 4's nesting.
fn nested(requirements: &[String]) -> String {
    format!("{ELEMENT_SET_OPEN}{}]", requirements.join(", "))
}

/// Every requirement the ELEMENT shape of `input_schema`'s `path` member declares, in the
/// order a clause states them, or `None` when that member is not a collection with
/// constrained elements.
///
/// `path` is matched against the schema's own TOP-LEVEL members, which is where this
/// model's constrained collections sit; a collection nested inside a structure member
/// resolves to `None` and its clause states the constraints that failed instead
/// ([`element_sets`]), which is a smaller set, never a wrong one.
fn modelled_element_requirements(input_schema: &Schema, path: &str) -> Option<Vec<String>> {
    let member = input_schema.members().iter().find(|member| {
        member
            .member_name()
            .is_some_and(|name| constraints::path::member(name) == path)
    })?;
    let wrapper = constraint_trait::<ElementConstraintsTrait>(
        member.traits()?,
        &ElementConstraintsTrait::TRAIT_ID,
    )?;
    let requirements = element_requirements(wrapper.inner(), range_bounds::element_range(path).as_ref());
    (!requirements.is_empty()).then_some(requirements)
}

/// One constraint trait off a trait map, downcast to the type that carries its bounds.
fn constraint_trait<'map, T: 'static>(traits: &'map TraitMap, id: &ShapeId) -> Option<&'map T> {
    traits.get(id)?.as_any().downcast_ref::<T>()
}

/// Every requirement an element shape declares, in the order a clause states them.
///
/// The ORDER is the one this service's recorded element-constraint clause shows
/// (`UpdateWorkloadIdentity`'s `allowedResourceOauth2ReturnUrls`, whose element shape
/// carries `@length(1, 2048)` and a `@pattern`, is stated as
/// `[… length less than or equal to 2048, … length greater than or equal to 1, … pattern: …]`):
/// the `@length` maximum, then its minimum, then the numeric bounds the same way, then the
/// `@pattern`, then an enumerated value set. A `@length` with no declared minimum states
/// `0`, the smallest length a Smithy `@length` can bound.
///
/// Empty when the element shape declares no constraint this module words.
///
/// `declared` is the `@range` the MODEL declares on that element shape, whose bounds a
/// requirement states as the model wrote them (rule 12); a compiled schema keeps no record
/// of the decimal, so without it a bound falls back to the framework's own rendering.
fn element_requirements(traits: &TraitMap, declared: Option<&range_bounds::DeclaredRange>) -> Vec<String> {
    let mut requirements: Vec<String> = Vec::new();
    if let Some(length) = constraint_trait::<LengthTrait>(traits, &LengthTrait::TRAIT_ID) {
        if let Some(max) = length.max {
            requirements.push(max_length(max));
        }
        requirements.push(min_length(length.min.unwrap_or(0)));
    }
    if let Some(range) = constraint_trait::<RangeTrait>(traits, &RangeTrait::TRAIT_ID) {
        if let Some(max) = range.max {
            requirements.push(max_value(&range_bounds::stated_max(declared, max)));
        }
        if let Some(min) = range.min {
            requirements.push(min_value(&range_bounds::stated_min(declared, min)));
        }
    }
    if let Some(pattern) = constraint_trait::<PatternTrait>(traits, &PatternTrait::TRAIT_ID) {
        requirements.push(pattern_requirement(pattern.regex));
    }
    if let Some(allowed) = constraint_trait::<EnumTrait>(traits, &EnumTrait::TRAIT_ID) {
        requirements.push(enum_requirement(allowed.values));
    }
    requirements
}

/// The requirement one violation states, or `None` for a class this module has no wording
/// for.
///
/// Every sentence is the framework's own
/// ([`tests::a_requirement_is_the_frameworks_own_sentence`] pins each against
/// [`Violation::message`]) except rule 3's `@pattern` rendering. They are spelled here
/// rather than read off a violation because rule 4's set is read off the MODEL, where
/// there is no violation to read a sentence from.
fn requirement_of(kind: &ViolationKind) -> Option<String> {
    Some(match kind {
        ViolationKind::MissingRequiredMember => "Member must not be null".to_string(),
        ViolationKind::MinLength(min) => min_length(*min),
        ViolationKind::MaxLength(max) => max_length(*max),
        ViolationKind::MinValue(min) => min_value(min),
        ViolationKind::MaxValue(max) => max_value(max),
        ViolationKind::Pattern(pattern) => pattern_requirement(pattern),
        ViolationKind::EnumValue(allowed) => enum_requirement(allowed),
        ViolationKind::UniqueItems => "Member must have unique values".to_string(),
        _ => return None,
    })
}

/// The `@length` maximum, as a requirement reads.
fn max_length(max: i64) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The `@length` minimum, as a requirement reads.
fn min_length(min: i64) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The `@range` maximum, as a requirement reads.
fn max_value(max: &str) -> String {
    format!("Member must have value less than or equal to {max}")
}

/// The `@range` minimum, as a requirement reads.
fn min_value(min: &str) -> String {
    format!("Member must have value greater than or equal to {min}")
}

/// What every form's `@pattern` requirement opens with, before the expression itself.
const PATTERN_REQUIREMENT: &str = "Member must satisfy regular expression pattern: ";

/// The `@pattern`, as a requirement reads: the expression UNANCHORED (rule 3), through the
/// tree's one implementation of that rendering.
fn pattern_requirement(pattern: &str) -> String {
    format!("{PATTERN_REQUIREMENT}{}", unanchored(pattern))
}

/// The `@pattern`, as the backend of rule 3's exception publishes it: the expression exactly as
/// the model spells it, the `^` and `$` that make the match total included
/// ([`policy_form::requirement`]).
fn pattern_requirement_as_written(pattern: &str) -> String {
    format!("{PATTERN_REQUIREMENT}{pattern}")
}

/// An enumerated value set, as a requirement reads.
fn enum_requirement<S: AsRef<str>>(values: &[S]) -> String {
    let values: Vec<&str> = values.iter().map(AsRef::as_ref).collect();
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}

/// A `@range` bound as it displays: an integral value without a trailing `.0`, a
/// fractional value with its decimals — the same rendering the framework's own clause uses,
/// so a bound read off the model here and one read off a violation agree.
///
/// `{bound:.0}` rather than a cast through `i64`: a narrowing cast SATURATES, so a bound
/// whose magnitude is past `i64`'s would advertise `i64::MAX` instead of what the model
/// declares.
fn render_bound(bound: f64) -> String {
    if bound.fract() == 0.0 && bound.is_finite() {
        format!("{bound:.0}")
    } else {
        format!("{bound}")
    }
}

/// The value half of a clause (rule 5).
///
/// * a value the model marks `@sensitive` is never quoted: the validating walk withholds it
///   as it records the violation and nothing puts it back, so the subject is the bare
///   `Value` whatever family the operation belongs to — the member and the requirement are
///   the whole of what a clause about such a member states;
/// * an ABSENT member has no value at all — there is nothing of the caller's to echo —
///   so a backend that echoes a value reports it as the null it was, while one of
///   [`VALUE_LESS_FAMILIES`] states no value token at all, the way it states none for a
///   value it does hold;
/// * under [`Echo::Suppressed`] the subject is the bare `Value`: the member and the
///   requirement are the whole of what the backends of [`VALUE_LESS_FAMILIES`] state;
/// * a clause stated at a COLLECTION member — because one of its ELEMENTS failed, or because
///   the collection's own `@length` did — echoes the collection the caller sent, when the
///   seam could render it in full;
/// * everything else echoes the value carried on the violation, which the seam has already
///   restored to the bytes the caller submitted.
fn subject(echo: Echo, violation: &Violation, rendered_list: Option<&String>) -> String {
    if violation.sensitive {
        return "Value".to_string();
    }
    if violation.value.is_none() && echo == Echo::Submitted {
        return "Value null".to_string();
    }
    match (echo, rendered_list) {
        (Echo::Suppressed, _) => "Value".to_string(),
        (Echo::Submitted, Some(rendered)) => format!("Value '{rendered}'"),
        (Echo::Submitted, None) => {
            format!("Value '{}'", violation.value.as_deref().unwrap_or_default())
        }
    }
}

#[cfg(test)]
mod tests {
    //! The clause rules, read off violations built here rather than off a request: the
    //! end-to-end half (which operation is worded which way, and the sets this model
    //! declares) is `tests/all/validation_message_rendering.rs`.

    use super::*;

    /// One violation of `kind` at `path`, for the value a request sent.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: value.map(str::to_owned),
            sensitive: false,
        }
    }

    /// The message for `violations` under `echo`, with no schema and no lists.
    fn stated(violations: &[Violation], echo: Echo) -> String {
        message(violations, None, echo, &HashMap::new()).expect("a violation is worded")
    }

    /// One violation and the clause each policy states for it.
    struct Row {
        /// What this row is a case of.
        case: &'static str,
        /// The member the violation names.
        path: &'static str,
        /// What the value failed.
        kind: ViolationKind,
        /// What the request put there, or `None` for a member it omitted.
        value: Option<&'static str>,
        /// The clause [`Echo::Submitted`] states.
        echoed: &'static str,
        /// The clause [`Echo::Suppressed`] states.
        suppressed: &'static str,
    }

    /// RULE 5 over the two policies, on the SAME violation: the member and the requirement
    /// are stated either way, and only the value differs.
    #[test]
    fn only_the_value_differs_between_the_two_policies() {
        let rows = [
            Row {
                case: "a @pattern on a name",
                path: "name",
                kind: ViolationKind::Pattern("^[a-zA-Z][a-zA-Z0-9_]{0,47}$".to_owned()),
                value: Some("1_starts_with_digit"),
                echoed: "Value '1_starts_with_digit' at 'name' failed to satisfy constraint: \
                         Member must satisfy regular expression pattern: \
                         [a-zA-Z][a-zA-Z0-9_]{0,47}",
                suppressed: "Value at 'name' failed to satisfy constraint: Member must \
                             satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9_]{0,47}",
            },
            Row {
                case: "a @length minimum",
                path: "clientToken",
                kind: ViolationKind::MinLength(33),
                value: Some("too-short"),
                echoed: "Value 'too-short' at 'clientToken' failed to satisfy constraint: \
                         Member must have length greater than or equal to 33",
                suppressed: "Value at 'clientToken' failed to satisfy constraint: Member must \
                             have length greater than or equal to 33",
            },
            Row {
                case: "a @range maximum",
                path: "eventExpiryDuration",
                kind: ViolationKind::MaxValue("365".to_owned()),
                value: Some("400"),
                echoed: "Value '400' at 'eventExpiryDuration' failed to satisfy constraint: \
                         Member must have value less than or equal to 365",
                suppressed: "Value at 'eventExpiryDuration' failed to satisfy constraint: \
                             Member must have value less than or equal to 365",
            },
            Row {
                // The set is enumerated in the order this endpoint enumerates one (rule 7,
                // `published_value_sets::enumerated`), which for these two values is not the
                // order they reached the clause in. This row is about the VALUE half, so it
                // states the enumeration that rule produces rather than restating it.
                case: "an enum value set",
                path: "view",
                kind: ViolationKind::EnumValue(vec!["full".to_owned(), "summary".to_owned()]),
                value: Some("partial"),
                echoed: "Value 'partial' at 'view' failed to satisfy constraint: Member must \
                         satisfy enum value set: [summary, full]",
                suppressed: "Value at 'view' failed to satisfy constraint: Member must \
                             satisfy enum value set: [summary, full]",
            },
            Row {
                // No value of the caller's either way: an absent member has nothing in it.
                // The echoing backends report it as the null it was; the suppressing ones
                // state no value token at all, the way they state none for a value the
                // request did carry.
                case: "an absent @required member",
                path: "name",
                kind: ViolationKind::MissingRequiredMember,
                value: None,
                echoed: "Value null at 'name' failed to satisfy constraint: Member must not \
                         be null",
                suppressed: "Value at 'name' failed to satisfy constraint: Member must \
                             not be null",
            },
        ];

        for row in rows {
            let case = row.case;
            let one = [violation(row.path, row.kind, row.value)];
            for (policy, expected) in [
                (Echo::Submitted, row.echoed),
                (Echo::Suppressed, row.suppressed),
            ] {
                let actual = stated(&one, policy);
                let expected = format!("1 validation error detected: {expected}");
                assert_eq!(
                    actual, expected,
                    "case {case:?} under {policy:?}: expected {expected:?}, got {actual:?}"
                );
            }
        }
    }

    /// RULE 1's ORDER over the clauses of ONE member: the `@length` FLOOR the value broke is
    /// stated ahead of the `@pattern` the same value broke, and every other requirement —
    /// the `@length` CEILING included — behind the expression, whichever order the
    /// validating walk collected them in.
    ///
    /// The rows span what that order generalises over: which bound the value broke (floor,
    /// ceiling), which other class joins the expression (a length ceiling, a numeric range),
    /// the order the walk handed the pair over in, and how many members one refusal names —
    /// the members themselves staying where the walk found them.
    #[test]
    fn one_members_clauses_run_its_length_floor_then_the_expression_then_the_rest() {
        let expression = "^[a-z][a-z0-9-]{1,63}$".to_owned();
        let published = "[a-z][a-z0-9-]{1,63}";
        let floor = "Member must have length greater than or equal to 2";
        let ceiling = "Member must have length less than or equal to 64";
        let pattern = format!("Member must satisfy regular expression pattern: {published}");

        // Each row: the case, the violations as the walk hands them over, and the requirement
        // of each clause in the order this endpoint states them.
        let rows: Vec<(&str, Vec<Violation>, Vec<String>)> = vec![
            (
                "a value past its ceiling, the walk's order",
                vec![
                    violation("rateLimitId", ViolationKind::MaxLength(64), Some("x")),
                    violation(
                        "rateLimitId",
                        ViolationKind::Pattern(expression.clone()),
                        Some("x"),
                    ),
                ],
                vec![pattern.clone(), ceiling.to_owned()],
            ),
            (
                "a value past its ceiling, the walk's order reversed",
                vec![
                    violation(
                        "rateLimitId",
                        ViolationKind::Pattern(expression.clone()),
                        Some("x"),
                    ),
                    violation("rateLimitId", ViolationKind::MaxLength(64), Some("x")),
                ],
                vec![pattern.clone(), ceiling.to_owned()],
            ),
            (
                "a value under its floor",
                vec![
                    violation("rateLimitId", ViolationKind::MinLength(2), Some("")),
                    violation(
                        "rateLimitId",
                        ViolationKind::Pattern(expression.clone()),
                        Some(""),
                    ),
                ],
                vec![floor.to_owned(), pattern.clone()],
            ),
            (
                "a numeric range beside the expression",
                vec![
                    violation(
                        "rateLimitId",
                        ViolationKind::MaxValue("100".to_owned()),
                        Some("x"),
                    ),
                    violation(
                        "rateLimitId",
                        ViolationKind::Pattern(expression.clone()),
                        Some("x"),
                    ),
                ],
                vec![
                    pattern.clone(),
                    "Member must have value less than or equal to 100".to_owned(),
                ],
            ),
            (
                "two members, each with its own pair",
                vec![
                    violation("branchName", ViolationKind::MaxLength(64), Some("x")),
                    violation("rateLimitId", ViolationKind::MaxLength(64), Some("x")),
                    violation(
                        "rateLimitId",
                        ViolationKind::Pattern(expression.clone()),
                        Some("x"),
                    ),
                    violation(
                        "branchName",
                        ViolationKind::Pattern(expression.clone()),
                        Some("x"),
                    ),
                ],
                vec![
                    pattern.clone(),
                    ceiling.to_owned(),
                    pattern.clone(),
                    ceiling.to_owned(),
                ],
            ),
        ];

        for (case, violations, requirements) in rows {
            let actual = stated(&violations, Echo::Submitted);
            // Only the ORDER is under test, so each stated clause is read back down to the
            // requirement it carries and the sequence compared against the expected one.
            let stated_requirements: Vec<String> = actual
                .split("; ")
                .filter_map(|clause| {
                    clause
                        .split_once("failed to satisfy constraint: ")
                        .map(|(_, requirement)| requirement.to_owned())
                })
                .collect();
            assert_eq!(
                stated_requirements, requirements,
                "case {case:?}: expected the clauses in that order, got {actual:?}"
            );
        }
    }

    /// RULE 1's ORDER is the serving BACKEND's: the resource of
    /// [`LENGTH_BOUNDS_FIRST_RESOURCES`] states the `@length` bound a value broke — its CEILING
    /// as much as its floor — ahead of the `@pattern` the same value broke, while every other
    /// resource states the ceiling behind the expression and only the floor ahead of it.
    ///
    /// The rows span what that key generalises over: which bound the value broke, and which
    /// backend answered — an operation of a listed resource, one of a resource that is not
    /// listed, one SHARING ITS FAMILY with a listed resource (the gateway's rate limits beside
    /// its rules, which is why the key is the resource and not the family), and a refusal that
    /// reached no operation at all.
    #[test]
    fn one_members_clauses_run_in_the_order_the_serving_backend_states_them() {
        let expression = "^[a-zA-Z][a-zA-Z0-9]{0,47}$".to_owned();
        let published = "[a-zA-Z][a-zA-Z0-9]{0,47}";
        let floor = "Member must have length greater than or equal to 1";
        let ceiling = "Member must have length less than or equal to 48";
        let pattern = format!("Member must satisfy regular expression pattern: {published}");

        // `/payments` and the gateway's `/rules` are listed resources and the gateway's
        // `/rate-limits` is not (`smithy_query(query="operation",operation="\
        // CreatePaymentManager,GetGatewayRule,GetGatewayRateLimit")` bind
        // `POST /payments/managers`, `GET /gateways/{gatewayIdentifier}/rules/{ruleId}` and
        // `GET /gateways/{gatewayIdentifier}/rate-limits/{rateLimitId}`).
        let payments: Option<&Schema> = Some(crate::ops::types::CREATE_PAYMENT_MANAGER_INPUT_SCHEMA);
        let rules: Option<&Schema> = Some(crate::ops::types::GET_GATEWAY_RULE_INPUT_SCHEMA);
        let rate_limits: Option<&Schema> =
            Some(crate::ops::types::GET_GATEWAY_RATE_LIMIT_INPUT_SCHEMA);

        // Each row: the case, the operation's input schema, the bound the value broke, and the
        // requirements in the order that backend states them.
        let rows: Vec<(&str, Option<&Schema>, ViolationKind, Vec<String>)> = vec![
            (
                "a value past its ceiling, a listed resource",
                payments,
                ViolationKind::MaxLength(48),
                vec![ceiling.to_owned(), pattern.clone()],
            ),
            (
                "a value under its floor, a listed resource",
                payments,
                ViolationKind::MinLength(1),
                vec![floor.to_owned(), pattern.clone()],
            ),
            (
                "a value past its ceiling, a listed resource nested in a family",
                rules,
                ViolationKind::MaxLength(48),
                vec![ceiling.to_owned(), pattern.clone()],
            ),
            (
                "a value past its ceiling, a sibling resource of that family",
                rate_limits,
                ViolationKind::MaxLength(48),
                vec![pattern.clone(), ceiling.to_owned()],
            ),
            (
                "a value under its floor, a sibling resource of that family",
                rate_limits,
                ViolationKind::MinLength(1),
                vec![floor.to_owned(), pattern.clone()],
            ),
            (
                "a value past its ceiling, no operation at all",
                None,
                ViolationKind::MaxLength(48),
                vec![pattern.clone(), ceiling.to_owned()],
            ),
        ];

        for (case, input_schema, bound, requirements) in rows {
            // The walk's order is the same for every row — only the family differs — so the
            // bound is handed over first and the expression behind it.
            let violations = [
                violation("name", bound, Some("p")),
                violation("name", ViolationKind::Pattern(expression.clone()), Some("p")),
            ];
            let actual = message(&violations, input_schema, Echo::Submitted, &HashMap::new())
                .expect("a violation is worded");
            let stated_requirements: Vec<String> = actual
                .split("; ")
                .filter_map(|clause| {
                    clause
                        .split_once(CLAUSE_MARKER)
                        .map(|(_, requirement)| requirement.to_owned())
                })
                .collect();
            assert_eq!(
                stated_requirements, requirements,
                "case {case:?}: expected the clauses in that order, got {actual:?}"
            );
        }
    }


    #[test]
    fn two_requirements_on_one_member_are_two_clauses() {
        let violations = [
            violation("name", ViolationKind::MinLength(1), Some("")),
            violation(
                "name",
                ViolationKind::Pattern("^[a-zA-Z][a-zA-Z0-9]{0,47}$".to_owned()),
                Some(""),
            ),
        ];
        let actual = stated(&violations, Echo::Submitted);
        let expected = "2 validation errors detected: Value '' at 'name' failed to satisfy \
                        constraint: Member must have length greater than or equal to 1; Value \
                        '' at 'name' failed to satisfy constraint: Member must satisfy regular \
                        expression pattern: [a-zA-Z][a-zA-Z0-9]{0,47}";
        assert_eq!(
            actual, expected,
            "case \"a length and a pattern on one member\": expected {expected:?}, got \
             {actual:?}"
        );
    }

    /// RULE 4 without a schema: several failing elements of ONE collection are a SINGLE
    /// clause, stated at the collection member with the constraints they broke — never at
    /// an element position.
    #[test]
    fn failing_elements_fold_into_one_clause_at_their_collection() {
        let pattern = ViolationKind::Pattern(r"^\w+:(\/?\/?)[^\s]+$".to_owned());
        let violations = [
            violation("urls.1.member", pattern.clone(), Some("not a url")),
            violation("urls.3.member", pattern, Some("nor this")),
            violation("urls.3.member", ViolationKind::MinLength(1), Some("")),
        ];
        let actual = stated(&violations, Echo::Suppressed);
        let expected = "1 validation error detected: Value at 'urls' failed to satisfy \
                        constraint: Member must satisfy constraint: [Member must satisfy \
                        regular expression pattern: \\w+:(\\/?\\/?)[^\\s]+, Member must have \
                        length greater than or equal to 1]";
        assert_eq!(
            actual, expected,
            "case \"three element violations of one list\": expected {expected:?}, got \
             {actual:?}"
        );
        assert!(
            !actual.contains(".member"),
            "case \"three element violations of one list\": a clause names the collection, \
             never an element position, got {actual:?}"
        );
    }

    /// RULE 1's envelope is the framework's own, pinned against the function that writes it
    /// — which this module cannot call for a nested requirement.
    #[test]
    fn the_envelope_is_the_frameworks_own() {
        for count in 1_usize..4 {
            let violations: Vec<Violation> = (0..count)
                .map(|index| {
                    violation(
                        &format!("member{index}"),
                        ViolationKind::MinLength(1),
                        Some(""),
                    )
                })
                .collect();
            let framework = constraints::envelope(&violations).expect("violations are worded");
            let clauses: Vec<String> = violations.iter().map(Violation::message).collect();
            let actual = envelope(&clauses).expect("clauses are worded");
            assert_eq!(
                actual, framework,
                "case {count} clause(s): expected the framework's envelope {framework:?}, got \
                 {actual:?}"
            );
        }
    }

    /// RULE 2/3: every requirement this module spells is the framework's own sentence,
    /// except that a `@pattern` is quoted unanchored — so a constraint class the framework
    /// words differently cannot drift out of step with it.
    #[test]
    fn a_requirement_is_the_frameworks_own_sentence() {
        let kinds = [
            ("an absent member", ViolationKind::MissingRequiredMember),
            ("a @length minimum", ViolationKind::MinLength(3)),
            ("a @length maximum", ViolationKind::MaxLength(2048)),
            ("a @range minimum", ViolationKind::MinValue("1".to_owned())),
            ("a @range maximum", ViolationKind::MaxValue("100".to_owned())),
            // Already unanchored, so rule 3 is the identity here and the two must agree.
            (
                "an unanchored @pattern",
                ViolationKind::Pattern(r"\S*".to_owned()),
            ),
            (
                "an enum value set",
                ViolationKind::EnumValue(vec!["A".to_owned(), "B".to_owned()]),
            ),
            ("@uniqueItems", ViolationKind::UniqueItems),
        ];
        for (case, kind) in kinds {
            let framework = violation("member", kind.clone(), None)
                .message()
                .rsplit_once(CLAUSE_MARKER)
                .map(|(_, requirement)| requirement.to_string())
                .expect("the framework states a requirement");
            let actual = requirement_of(&kind).expect("this module words the class");
            assert_eq!(
                actual, framework,
                "case {case:?}: expected the framework's sentence {framework:?}, got {actual:?}"
            );
        }
    }

    /// RULE 3 goes through the tree's one `unanchored`: the model's outer `^`/`$` pair is
    /// dropped positionally, and an expression without one is quoted as the model spells it.
    #[test]
    fn a_pattern_is_quoted_without_its_whole_value_anchors() {
        // (case, the model's expression, what the clause quotes). The rows span this
        // model's own pattern shapes and the shapes the rule must leave alone.
        let rows: [(&str, &str, &str); 7] = [
            (
                "a name's character class",
                "^[a-zA-Z][a-zA-Z0-9_]{0,47}$",
                "[a-zA-Z][a-zA-Z0-9_]{0,47}",
            ),
            (
                "a RoleArn, whose class negation is not an anchor",
                "^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$",
                "arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+",
            ),
            (
                "a version's anchored group",
                "^([1-9][0-9]{0,4})$",
                "([1-9][0-9]{0,4})",
            ),
            ("anchored at the start only", "^arn:aws:", "^arn:aws:"),
            ("anchored at the end only", "[0-9]{12}$", "[0-9]{12}$"),
            // The outer pair is dropped POSITIONALLY — see
            // `service_common::validation::unanchored`, the tree's one implementation of
            // this rule: the published expression is the service's own with that pair
            // written around it, so a top-level alternation does not keep it (a lambdacore
            // recording shows AWS dropping it from one). An expression that anchors inside
            // its branches has no outer pair and is quoted verbatim.
            ("a fully anchored alternation", "^a$|^b$", "a$|^b"),
            ("anchors inside the branches", "(^a$)|(^b$)", "(^a$)|(^b$)"),
        ];
        for (case, modelled, expected) in rows {
            let stated = requirement_of(&ViolationKind::Pattern(modelled.to_owned()))
                .expect("a pattern is worded");
            let actual = stated
                .rsplit_once("pattern: ")
                .map(|(_, quoted)| quoted.to_string())
                .expect("a pattern clause quotes an expression");
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {modelled:?} to be quoted as {expected:?}, got \
                 {actual:?}"
            );
        }
    }

    /// RULE 10: the member path a clause names is this model's own traversal to the
    /// offending member — the union variants the read of an absent member does not name
    /// restored — while a path the model already traverses, or reads more than one way, is
    /// stated exactly as the walk reported it.
    ///
    /// Sources: `smithy_query(query="closure", operation="CreateGatewayTarget")` for the
    /// union chains (`TargetConfiguration` = union{`mcp` -> `McpTargetConfiguration` =
    /// union{`apiGateway` -> `ApiGatewayTargetConfiguration`, `lambda` ->
    /// `McpLambdaTargetConfiguration`, …}, …} and `PrivateEndpoint` =
    /// union{`managedVpcResource` -> `ManagedVpcResource`, …}) and
    /// `smithy_query(query="operation", operation="UpdateGatewayTarget")` for the member
    /// paths that cross none.
    #[test]
    fn a_member_path_is_this_models_own_traversal() {
        // (case, the path the walk reports, the path the model traverses)
        let rows: [(&str, &str, &str); 7] = [
            (
                "a member two union variants in",
                "targetConfiguration.stage",
                "targetConfiguration.mcp.apiGateway.stage",
            ),
            (
                "a member one structure further in, under the same two variants",
                "targetConfiguration.apiGatewayToolConfiguration.toolFilters",
                "targetConfiguration.mcp.apiGateway.apiGatewayToolConfiguration.toolFilters",
            ),
            (
                "another variant of the same union",
                "targetConfiguration.lambdaArn",
                "targetConfiguration.mcp.lambda.lambdaArn",
            ),
            (
                "a different union of the same request",
                "privateEndpoint.vpcIdentifier",
                "privateEndpoint.managedVpcResource.vpcIdentifier",
            ),
            (
                "a path that already names its variants is unchanged",
                "targetConfiguration.mcp.apiGateway.stage",
                "targetConfiguration.mcp.apiGateway.stage",
            ),
            (
                "a member at the top of an input, crossing no union",
                "targetConfiguration",
                "targetConfiguration",
            ),
            (
                "a member no shape of this model declares",
                "somethingElse.notAMember",
                "somethingElse.notAMember",
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = MODELLED_PATHS.modelled(reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Nothing to word is `None`, so the framework's own answer stands.
    #[test]
    fn no_violation_is_worded_at_all() {
        assert!(
            refusal(&[], None, Echo::Submitted, &HashMap::new(), &[]).is_none(),
            "expected no violations to state nothing"
        );
    }
}
