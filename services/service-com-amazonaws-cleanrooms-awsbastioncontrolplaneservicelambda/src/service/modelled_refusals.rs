// SPDX-License-Identifier: CC0-1.0

//! How this service answers a request a MODELLED input constraint refuses: in the
//! `ValidationException` its own model declares, carrying every member that shape has.
//!
//! RULE: `com.amazonaws.cleanrooms#ValidationException` declares `message`, `reason`
//! (`ValidationExceptionReason`) and `fieldList` (a list of `ValidationExceptionField`,
//! each carrying a required `name` and a required `message`) —
//! `smithy_query(query="shape",shape="ValidationException")` reports all three — so every
//! input-validation refusal this service states carries the reason naming the failure's
//! class, one `fieldList` entry per FIELD VIOLATION naming the offending input parameter and
//! restating its constraint sentence, and a `message` that states exactly those entries'
//! sentences inside this API's own "invalid request parameter" envelope: the SINGULAR
//! sentence for one field violation, and the PLURAL one, whose clauses are a bracketed,
//! comma-joined list, for more than one. A refusal a HANDLER raises already carries all
//! three (`crate::ops::create_collaboration`, and every other operation that words a rule
//! of its own); this module is the same body for the refusals the request BOUNDARY raises.
//!
//! # Why it has to be applied here
//!
//! A value outside a modelled constraint never reaches a handler: the framework's own walk
//! refuses it and renders that refusal through its pre-dispatch envelope, which carries an
//! error code and ONE message and has no member for anything else
//! (`vendor/smithy-server-runtime/src/pre_dispatch.rs`), and `Service::override_refusal`
//! can replace only those two. A client branching on `reason`, or pointing a form field at
//! `fieldList[].name`, is then handed nothing at all, and the message reads in the generic
//! aggregate form rather than this API's.
//!
//! The seam that CAN answer in a modelled shape is an operation wrapper handed back from
//! `Service::override_operation`: it sees the request before the framework's walk renders
//! anything, so [`InModelledEnvelope`] collects the refusal itself — through
//! `service_common::validation::refusing_violations_with_rendered_collections_over`, which is
//! the framework's OWN deserializer and constraint walk, so it cannot find a different set of
//! violations from the walk that follows it, and which hands over the COLLECTIONS the request
//! carried beside them (no violation carries the collection a member held) — and serializes
//! the model's `ValidationException` through this
//! service's own protocol. Nothing else is re-implemented: a request this wrapper does not
//! refuse is handed to the generated `ErasedOperation::run`, which owns deserialize ->
//! validate -> handle -> serialize, telemetry and every modelled error.
//!
//! The CLAUSE each sentence is built from is the framework's own
//! (`aws_smithy_schema_server::constraints::Violation::message`), shared with every other
//! emulated service: what belongs to this service is the envelope those clauses are stated
//! in and the two structured members beside it. Several parts of the clause are this API's
//! own too, each taken from the shared home for that rendering rather than spelled here:
//!
//! * a `@pattern` is quoted as the expression the WHOLE value has to satisfy: the model's
//!   text without the `^`/`$` pair it writes to demand a whole-value match, and with each end
//!   the model leaves OPEN spelled as the unconstrained run that end admits ([`as_stated`],
//!   over `service_common::validation::whole_value_expression_over_inner_anchors`). The CHECK
//!   still runs the model's pattern as written; only the text advertised back is rendered.
//! * a value outside an enumerated type's set is reported as having MISSED that set —
//!   `Member is not a valid entry in the enum value set` — rather than beside the values the
//!   set holds, which is what the framework's own sentence lists ([`stated_clause`], over
//!   `service_common::validation_message::enum_membership_clause`). This API does not
//!   publish the admissible set in a refusal.
//! * a `@length` clause about a COLLECTION quotes the collection the request carried, in the
//!   form a list or a map is echoed in, rather than a count of what it held: the collection
//!   the collecting walk rendered for that member — element for element, a list of
//!   STRUCTURES included — and, for one it rendered nothing for, the empty list `[]` or the
//!   empty map `{}` its own summary determines completely ([`as_stated`], over
//!   `service_common::validation_message::quoting_the_submitted_collection` and
//!   `…::quoting_an_empty_submitted_collection`).
//! * a clause about a member whose value the MODEL does not disclose states NO value, so a
//!   refusal a client logs has not been handed the value with it
//!   ([`withholding_sensitive`], over [`super::withheld_members`]).
//! * a constraint one of a list's ELEMENTS broke is stated ONCE at the list member, with the
//!   element shape's whole declared constraint set nested inside, rather than at the
//!   synthetic element position the walk reports it at ([`super::element_clauses`]).
//!
//! The ORDER the stated clauses are then listed in is the validator's own
//! ([`super::stated_order`]), not the order the walk collected them in.
//!
//! # An expression the boundary declares and cannot apply
//!
//! Every text member of this model declares a `@pattern` whose TEXT no engine of this tree
//! compiles — a negative look-ahead the `regex` crate has no look-around for, over a
//! character class spelled in UTF-16 surrogate halves — and an expression that does not
//! compile is treated as SATISFIED, so the requirement it states would reach no request and
//! a value AWS refuses as invalid input would travel into a handler instead. That
//! requirement is applied here, as the class it is ([`super::modelled_patterns`], over
//! `service_common::unapplied_patterns`, the shared home for a requirement a published
//! expression leaves unenforced). The violations it reports are stated in the SAME envelope
//! as the walk's, merged into one counted refusal, and each clause quotes the member's
//! DECLARED expression — so which engine could compile that expression changes nothing about
//! how the request is answered.

use std::collections::HashSet;
use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};

use crate::ops::types::{
    ValidationException, ValidationExceptionField, SCHEMA_VALIDATION_EXCEPTION,
};

/// The wire error code (`__type` / `x-amzn-errortype`) of this service's input-validation
/// refusal: the shape the model lists as the common error of every operation
/// (`smithy_query(query="service_info")` reports `ValidationException` as this service's
/// one common error), and the same name a handler-returned one carries.
pub(crate) const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// The status that shape's own `@httpError` declares.
pub(crate) const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The fixed opening of the message this API states ONE bad request parameter with. The
/// clause that follows it names the member, the value it held and the constraint it broke;
/// the sentence then closes with [`SENTENCE_CLOSE`].
const INVALID_PARAMETER_OPENING: &str = "The following request parameter is invalid: ";

/// The fixed opening of the message this API states SEVERAL bad request parameters with:
/// the plural sentence, whose clauses are a bracketed, comma-joined LIST so a client can
/// recover the individual violations from it. It closes with [`INVALID_PARAMETERS_CLOSE`].
const INVALID_PARAMETERS_OPENING: &str = "The following request parameters are invalid: [";

/// How two clauses of the plural sentence are joined.
const CLAUSE_SEPARATOR: &str = ", ";

/// How the plural sentence closes: the list's bracket, then the sentence's own close.
const INVALID_PARAMETERS_CLOSE: &str = "].";

/// How the sentence closes.
const SENTENCE_CLOSE: &str = ".";

/// The greatest number of clauses ONE refusal of this service states.
///
/// The ceiling the shared collecting walk itself collects under
/// (`service_common::validation::MAX_VIOLATIONS`), taken from there rather than restated as
/// a literal of this module, so the two cannot drift. It bounds what a refusal of this
/// service renders, which is twice per violation (a clause and a `fieldList` entry).
const MAX_STATED_CLAUSES: usize = service_common::validation::MAX_VIOLATIONS;

/// The path segment the constraint walk steps from a collection into its element with
/// (`aws_smithy_schema_server::constraints::path`, whose `element`/`entry` both end in it).
const COLLECTION_STEP: &str = "member";

/// The member POSITIONS the collecting walk may visit while composing the collections a
/// clause of this service quotes.
///
/// A collection renders only when every one of its children was walked, so the ceiling is
/// read off the MODEL: the largest collection of STRUCTURES this model declares admits 50
/// three-member elements (`AnalysisParameterList` of `AnalysisParameter`,
/// `smithy_query(query="shape", shape="AnalysisParameterList")`), which occupy four positions
/// each, and the largest collection of scalars admits 200 of them (`TagMap`); a request
/// refused by such a bound carries one more. 1024 covers both with room for the rest of the
/// request, and is a model constant rather than a request-sized one: a caller sending more
/// than it covers gets the framework's own count summary back, which is the fail-safe
/// direction.
const RENDERED_POSITIONS: usize = 1024;

/// The input parameter a `fieldList` entry NAMES: the LEAF member of `path`, which is the
/// member the constraint is declared on.
///
/// The constraint walk spells a violation's position as the dotted trail of member names
/// from the operation input inwards, with a collection step adding the element's position
/// (or a map entry's key) and then [`COLLECTION_STEP`]. A `fieldList` entry names the input
/// PARAMETER rather than the position, so those trailing collection steps are dropped: a
/// value inside a list belongs to the member that holds the list.
fn field_name(path: &str) -> &str {
    let mut segments = path.split('.').rev().peekable();
    while let Some(segment) = segments.peek() {
        // A collection step, and the position or key that precedes it, name no member.
        if *segment == COLLECTION_STEP {
            segments.next();
            segments.next();
            continue;
        }
        break;
    }
    segments.next().unwrap_or(path)
}

/// `violation` as this service STATES it: the same member and failed rule, with a
/// `@pattern` quoted the way this API advertises one — the expression the WHOLE value must
/// satisfy, which is the model's text with the `^`/`$` pair it writes around it dropped and
/// each end it leaves OPEN spelled with the unconstrained run that end admits — a COLLECTION
/// quoted as the collection the request carried rather than as a count of what it held, and
/// the value half DROPPED for a member the model does not disclose.
///
/// The pattern rendering is
/// `service_common::validation::whole_value_expression_over_inner_anchors`'s and the
/// collection quoting is `service_common::validation_message::quoting_the_submitted_collection`'s
/// (and, for the empty collection its own summary determines,
/// `…::quoting_an_empty_submitted_collection`'s), called rather than restated, so this service
/// cannot read the anchors — or render a collection — differently from the services that state
/// the same renderings. Every other violation class is stated exactly as the walk reported it.
fn as_stated(violation: &Violation, collections: &Collections) -> Violation {
    let stated = match &violation.kind {
        ViolationKind::Pattern(pattern) => Violation {
            kind: ViolationKind::Pattern(
                service_common::validation::whole_value_expression_over_inner_anchors(pattern),
            ),
            ..violation.clone()
        },
        // `ViolationKind` is `#[non_exhaustive]`: a class this service renders no differently
        // keeps the shared clause.
        _ => violation.clone(),
    };
    // A `@length` clause about a list or a map quotes the collection the request carried,
    // whatever its elements are: the collecting walk renders each collection the request held
    // and hands it over keyed by the member path a clause about it is stated at, so a list of
    // STRUCTURES is quoted element for element rather than as a count of what it held.
    let stated = match collections.get(&stated.path) {
        Some(rendered) => service_common::validation_message::quoting_the_submitted_collection(
            stated,
            service_common::validation::SubmittedEcho::Rendered(rendered.clone()),
        ),
        // A collection that walk rendered nothing for — one past the bounds it states — is
        // still determined completely by its summary where that summary states NO element, so
        // an empty list is quoted `[]` and an empty map `{}`.
        None => service_common::validation_message::quoting_an_empty_submitted_collection(stated),
    };
    // The value half is dropped where the model does not disclose the member's value, which
    // is the form the framework itself writes for a violation recorded on a `@sensitive`
    // member ([`super::withheld_members`] states which members those are, and why the walk's
    // own mark does not cover them all).
    withholding_sensitive(stated)
}

/// `violation` with its value half DROPPED where the model does not disclose the member's
/// value — on the member itself or on any shape it was reached through
/// ([`super::withheld_members`]).
///
/// Stated by marking the violation as one whose value is withheld rather than by spelling a
/// clause here: the framework's own clause for such a violation names the member and the
/// requirement and quotes nothing
/// (`aws_smithy_schema_server::constraints::Violation::message`), so the words of a withheld
/// clause stay where every other clause's words are.
fn withholding_sensitive(violation: Violation) -> Violation {
    if !super::withheld_members::withholds_value(&violation.path) {
        return violation;
    }
    Violation {
        value: None,
        sensitive: true,
        ..violation
    }
}

/// The clause this service states `violation` with: a constraint one of a list's ELEMENTS
/// broke stated at the list member ([`super::element_clauses`]), else [`as_stated`]'s
/// violation under the framework's own sentence, with the one requirement this API words
/// differently — a value outside an enumerated type's set, reported as having missed the set
/// rather than beside the values the set holds
/// (`service_common::validation_message::enum_membership_clause`, the tree's home for that
/// requirement).
fn stated_clause(violation: &Violation, stated_by: &StatedBy<'_>) -> String {
    // A constraint one of a list's ELEMENTS broke is stated at the list member, with the
    // element shape's whole set nested inside ([`super::element_clauses`]) — so one offending
    // element and two are one field violation about the input parameter the request sent.
    if let Some(grouped) = super::element_clauses::grouped_clause(
        violation,
        stated_by.declaring,
        |collection| stated_by.quoted_collection(collection),
    ) {
        return grouped;
    }
    let stated = as_stated(violation, stated_by.collections);
    service_common::validation_message::enum_membership_clause(&stated)
        .unwrap_or_else(|| stated.message())
}

/// The clause each of `violations` is stated with, one per violation, in the order the walk
/// found them — which is not the order they are STATED in ([`super::stated_order`] places
/// the entries this builds).
fn stated_clauses(violations: &[Violation], stated_by: &StatedBy<'_>) -> Vec<String> {
    violations
        .iter()
        .map(|violation| stated_clause(violation, stated_by))
        .collect()
}

/// The collections one request carried, rendered as a clause quotes one and keyed by the
/// member path a clause about each is stated at
/// (`service_common::validation::refusing_violations_with_rendered_collections_over`).
type Collections = std::collections::HashMap<String, String>;

/// What a refusal is stated FROM beside its violations: the request's own collections, and
/// the shapes an element constraint set is read off.
///
/// Both are facts about the request that was refused rather than about one violation — no
/// violation carries the collection a member held, and the set a grouped clause nests is the
/// model's — so they travel together to every clause of one refusal.
struct StatedBy<'r> {
    /// The collections the request carried ([`Collections`]).
    collections: &'r Collections,
    /// The shapes a collection member is looked up in: the input schema of the operation the
    /// request named, which declares its own members' element constraints. Empty for a seam
    /// that names no operation, where every clause stays the framework's own.
    declaring: &'r [&'static aws_smithy_schema::Schema],
}

impl StatedBy<'_> {
    /// The collection `member` held, as the clause stated at it quotes one, and `None` where
    /// the clause states no value: a member whose value the model does not disclose, and a
    /// collection the collecting walk rendered nothing for.
    fn quoted_collection(&self, member: &str) -> Option<String> {
        if super::withheld_members::withholds_value(member) {
            return None;
        }
        self.collections.get(member).cloned()
    }
}

/// The sentence this service states for `clauses`: the fixed opening, the clauses, and the
/// close. `None` when there is nothing to state.
///
/// ONE clause is stated in the SINGULAR sentence; two or more in the PLURAL one, whose
/// clauses are a bracketed, comma-joined list — so a client splitting the sentence on that
/// list recovers the individual field violations, which is what the one number of them
/// decides.
fn invalid_parameter_message(clauses: &[String]) -> Option<String> {
    match clauses {
        [] => None,
        [only] => Some(format!(
            "{INVALID_PARAMETER_OPENING}{only}{SENTENCE_CLOSE}"
        )),
        several => Some(format!(
            "{INVALID_PARAMETERS_OPENING}{}{INVALID_PARAMETERS_CLOSE}",
            several.join(CLAUSE_SEPARATOR)
        )),
    }
}

/// The `ValidationException` this service answers `violations` with, or `None` when there
/// is nothing to refuse.
///
/// `reason` is `FIELD_VALIDATION_FAILED`: every violation here is a member of the request
/// that failed its declared rule, which is the one class of the model's four
/// (`ValidationExceptionReason`: FIELD_VALIDATION_FAILED | INVALID_CONFIGURATION |
/// INVALID_QUERY | IAM_SYNCHRONIZATION_DELAY) that names an input field — the other three
/// are raised by handlers that know the configuration, the query or the role they are about.
/// `fieldList` carries one entry per FIELD VIOLATION, in the order the walk found them, each
/// naming the input parameter ([`field_name`]) and restating that violation's own clause;
/// two violations that would state the identical entry state it once, so one offending list
/// is one entry however many of its elements broke a rule. The sentence states exactly those
/// entries' clauses, so the message a client parses and the entries it reads positionally
/// cannot disagree.
///
/// Both halves are BOUNDED here, not only by the walk that collected the violations: this
/// body renders each violation twice — once as a clause of the sentence and once as a
/// `fieldList` entry — so the size of one response, and the work it costs, stay constants of
/// this tree rather than something a request chooses by breaking one rule per element of a
/// collection it sends ([`MAX_STATED_CLAUSES`]). The entries are deduplicated through a SET,
/// so one message costs a hash per violation rather than a scan of everything already
/// stated: every element of one collection states the SAME entry name, because
/// [`field_name`] drops the element's position, so a scan would compare the full clause of
/// every prior entry for each of them.
fn stated_validation_exception(
    violations: &[Violation],
    stated_by: &StatedBy<'_>,
) -> Option<ValidationException> {
    let stated = &violations[..violations.len().min(MAX_STATED_CLAUSES)];
    let clauses = stated_clauses(stated, stated_by);
    let mut already: HashSet<(&str, &str)> = HashSet::with_capacity(stated.len());
    let mut field_list: Vec<ValidationExceptionField> = Vec::with_capacity(stated.len());
    for (violation, clause) in stated.iter().zip(&clauses) {
        let name = field_name(&violation.path);
        if already.insert((name, clause.as_str())) {
            field_list.push(ValidationExceptionField {
                name: name.to_string(),
                message: clause.clone(),
            });
        }
    }
    // The clauses are stated in the order the validator's own table holds them, not in the
    // order the walk collected them ([`super::stated_order`]), and the sentence states
    // exactly those entries' clauses in that order.
    super::stated_order::in_stated_table_order(&mut field_list);
    let message = invalid_parameter_message(
        &field_list
            .iter()
            .map(|entry| entry.message.clone())
            .collect::<Vec<String>>(),
    )?;
    Some(ValidationException {
        message: Some(message),
        reason: Some(crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string()),
        field_list: Some(field_list),
    })
}

/// The `ValidationException` this service answers `violations` with, for a caller that holds
/// the violations ALONE — a handler stating a violation of a member the boundary walk judges
/// none of ([`crate::state::tagging_plane_arn`]), and this service's own refusal seam.
///
/// The same body every boundary refusal is stated by, with no request to read a collection
/// off and no operation naming the shapes an element set is declared by: a clause that would
/// need either is stated as the violation earns it on its own.
pub(crate) fn constraint_validation_exception(
    violations: &[Violation],
) -> Option<ValidationException> {
    stated_validation_exception(
        violations,
        &StatedBy {
            collections: &Collections::new(),
            declaring: &[],
        },
    )
}

/// The refusal a HANDLER's own check of a modelled constraint states, in this service's
/// envelope: [`constraint_validation_exception`] over `violations`, with the value each
/// clause quotes restored to the one the REQUEST carried.
///
/// Why the restoration: the framework's validating walk elides a long value at its own echo
/// ceiling as it records a violation, and this model declares members whose `@length`
/// maximum is above that ceiling, so a clause built from the recorded violation alone could
/// never quote in full the value its bound refuses — which is the one thing a constraint
/// message always does. The boundary's own path restores the echo from the request bytes
/// (`service_common::validation::refusing_violations_with_rendered_collections_over`); a
/// handler already HAS the value, so it restores it here, under the one ceiling a clause of
/// this tree quotes a value at (`service_common::validation::quoted_echo`), and the two paths
/// cannot carry different ceilings.
///
/// The CHECK is still made against the value the caller sent: only what the clause quotes
/// is rendered here. A member whose value this API does not disclose still states none, in
/// this path as in the boundary's: the restored value reaches the same clause builder
/// ([`withholding_sensitive`]).
pub(crate) fn handler_constraint_refusal(
    violations: Vec<Violation>,
    submitted: &str,
) -> Option<ValidationException> {
    let quoted = service_common::validation::quoted_echo(submitted).into_owned();
    let restored: Vec<Violation> = violations
        .into_iter()
        .map(|violation| Violation {
            value: Some(quoted.clone()),
            ..violation
        })
        .collect();
    constraint_validation_exception(&restored)
}

/// How this service states a refusal the FRAMEWORK still renders, or `None` to keep the
/// framework's own wording.
///
/// [`InModelledEnvelope`] answers an input-constraint refusal in the modelled shape before
/// this seam is reached, so what is left here is the refusal that reaches the framework's
/// walk anyway. Wording it from the same violations keeps the two paths from disagreeing;
/// the seam carries only a code and a message, so `reason` and `fieldList` cannot travel
/// with it. An authentication refusal keeps the framework's wording: it is not an
/// input-constraint failure, and it names no member.
pub(crate) fn refused_constraint(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The same ceiling the modelled body states its clauses under, for the same reason.
    let stated = &violations[..violations.len().min(MAX_STATED_CLAUSES)];
    // This seam holds no request and names no operation, so a clause that needs either —
    // the collection a member held, the element set a list declares — is not stated here:
    // every clause is the one a violation earns on its own.
    let mut clauses = stated_clauses(
        stated,
        &StatedBy {
            collections: &Collections::new(),
            declaring: &[],
        },
    );
    // Stated exactly as the modelled body states its entries ([`super::stated_order`]): an
    // identical clause once — two violations stating one clause are ONE field violation,
    // which is what decides the singular or plural sentence — and in the order the
    // validator's own table holds them.
    super::stated_order::clauses_in_stated_table_order(&mut clauses);
    Some(Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: invalid_parameter_message(&clauses)?,
    })
}

/// One modelled operation, served with the refusals it owes stated in this service's own
/// `ValidationException`.
///
/// The operation behind it is held ERASED and its two reads as function POINTERS, so this is
/// ONE type with ONE body for all of this service's hundred operations rather than one per
/// operation: nothing below depends on WHICH operation carried the request beyond the input
/// schema and the two reads, and the one integration-test binary of this workspace links
/// every service crate unoptimised, where a per-operation copy of a body that does not depend
/// on the operation is paid for in full.
///
/// The cost is DELIBERATE: a request that IS refused is read twice, once here and once by
/// the walk, because the framework hands no already-built input to an operation. Both reads
/// are the framework's own, over bytes its body limits already bound.
pub struct InModelledEnvelope {
    operation: Box<dyn ErasedOperation>,
    served: ServedOperation,
}

/// What ONE operation contributes to stating its own refusals: its input schema and the two
/// reads bound to it, as plain function pointers.
///
/// Read off the operation's own [`Operation`] impl when it is wrapped ([`InModelledEnvelope::new`]),
/// so none of them can drift from the operation behind the wrapper.
#[derive(Clone, Copy)]
struct ServedOperation {
    /// The shape the request is read and validated against, and the one the element set a
    /// grouped clause nests is declared by.
    input_schema: &'static aws_smithy_schema::Schema,
    /// The collecting walk bound to that schema ([`collect_for`]).
    collect: CollectViolations,
    /// The reading of the requirement this model's own expressions state and no engine of
    /// this tree applies from their text ([`unapplied_for`]).
    unapplied: CollectUnapplied,
}

/// How this wrapper reads one request for the violations the framework's own walk finds,
/// and the COLLECTIONS the request carried, bound to ONE operation's input schema.
type CollectViolations =
    fn(&dyn ServerHttpProtocol, &RtRequest) -> (Vec<Violation>, Collections);

/// How it reads the same request for the expressions that walk DECLARES and cannot apply,
/// bound to the same schema.
type CollectUnapplied = fn(
    &dyn ServerHttpProtocol,
    &RtRequest,
) -> Vec<(Violation, service_common::validation::SubmittedEcho)>;

/// Read `req` for `O`'s violations and the collections it carried, through the tree's shared
/// collecting walk.
///
/// One of the two bodies that are generic in the operation, and deliberately the smallest:
/// it names `O`'s input reader and nothing else, so what is compiled per operation is this
/// call and not the walk behind it. The rendering is the walk's own, over the members a
/// structure was SUBMITTED with, so a list of structures is quoted element for element.
fn collect_for<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> (Vec<Violation>, Collections) {
    service_common::validation::refusing_violations_with_rendered_collections_over::<O>(
        protocol,
        req,
        RENDERED_POSITIONS,
        service_common::validation::PrintedStructures::MembersSubmitted,
        service_common::validation::modelled_instant,
    )
}

/// Read `req` for the requirement this model's expressions state and no engine of this tree
/// can apply from their text (see [`super::modelled_patterns`]): a value outside it is as
/// much a refusal of the request as a value outside a bound.
///
/// The other body generic in the operation, and the same shape as [`collect_for`]. It reads
/// EVERY position of the built request rather than the input's own members alone, because
/// this model declares such an expression on the member of a nested structure — the bucket a
/// result configuration names sits three shapes below the input — and a position no member
/// schema can name is still a member the requirement holds for.
fn unapplied_for<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<(Violation, service_common::validation::SubmittedEcho)> {
    service_common::unapplied_patterns::violations_outside_the_applied_class_everywhere::<O>(
        protocol,
        req,
        super::modelled_patterns::applied_class,
    )
}

impl InModelledEnvelope {
    /// Wrap one operation, already constructed from the shared engine.
    pub fn new<O>(operation: O) -> Self
    where
        O: Operation + ErasedOperation + 'static,
    {
        Self {
            served: ServedOperation {
                input_schema: O::INPUT_SCHEMA,
                collect: collect_for::<O>,
                unapplied: unapplied_for::<O>,
            },
            operation: Box::new(operation),
        }
    }
}

impl ErasedOperation for InModelledEnvelope {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol is read, used and dropped before the await below: it is reached
            // through `&dyn ErasedServiceDefinition`, which is not `Sync`, and this future
            // is.
            {
                let protocol = served_protocol(svc);
                // The violations of this request, and with them the COLLECTIONS it carried:
                // a clause stated at a collection member quotes the collection rather than a
                // count of what it held, which no violation carries and only the request can
                // answer ([`collect_for`]).
                let (walked, collections) = (self.served.collect)(protocol, req);
                // The requirement this model's expressions STATE and no engine of this tree
                // can apply from their text, applied as the class it is ([`unapplied_for`]).
                // Stated together with the walk's own clauses, so a request breaking both is
                // ONE counted refusal with a clause for each, and each clause quotes the
                // member's declared expression.
                let outside = (self.served.unapplied)(protocol, req);
                if let Some(refusal) = refused_in_envelope(
                    protocol,
                    self.served.input_schema,
                    walked,
                    outside,
                    &collections,
                ) {
                    return refusal;
                }
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The protocol the framework's own dispatch sequence reads this service's requests with:
/// the author's `Service::override_protocol` where it states one — this service states none
/// — else the model-derived codec. The SAME codec, so a value this wrapper reads is the
/// value the walk behind it reads.
pub(super) fn served_protocol(svc: &dyn Service) -> &dyn ServerHttpProtocol {
    svc.override_protocol()
        .unwrap_or_else(|| svc.definition().protocol())
}

/// This service's answer to the two sets of violations one request can earn — the collecting
/// walk's, and the ones the applied class of this model's own expressions reports — or `None`
/// when the request is not refused here.
///
/// Everything after the two reads: the echo beside an unapplied-pattern violation is dropped
/// (the violation itself already carries the value this service's clause quotes), the two sets
/// are stated as ONE counted refusal, and that refusal is serialized in the modelled envelope.
///
/// It is a FUNCTION of the input schema rather than of the operation, so this body is compiled
/// once for the whole service instead of once per operation: this crate's every operation is
/// wrapped ([`in_modelled_envelope`]), and the one integration-test binary of this workspace
/// links every service crate unoptimised, where a per-operation copy of a body that does not
/// depend on the operation is paid for in full.
fn refused_in_envelope(
    protocol: &dyn ServerHttpProtocol,
    input_schema: &'static aws_smithy_schema::Schema,
    walked: Vec<Violation>,
    outside: Vec<(Violation, service_common::validation::SubmittedEcho)>,
    collections: &Collections,
) -> Option<RtResponse> {
    let outside: Vec<Violation> = outside
        .into_iter()
        .map(|(violation, _echo)| violation)
        .collect();
    let violations =
        service_common::unapplied_patterns::stated_together(input_schema, walked, outside);
    validation_exception(
        protocol,
        &violations,
        &StatedBy {
            collections,
            declaring: ::std::slice::from_ref(&input_schema),
        },
    )
}

/// This service's answer to `violations`: the modelled `ValidationException` at the status
/// its shape declares, serialized through the model's own schema — so the body carries the
/// modelled members, the `__type` discriminator and the `x-amzn-errortype` header restJson1
/// resolves an error SHAPE from, exactly as a handler-returned one does.
///
/// `None` when there is nothing to refuse, and when the error could not be serialized at
/// all — which leaves the framework's walk to refuse the request in its own envelope rather
/// than answering a 400 that drops the diagnosis.
fn validation_exception(
    protocol: &dyn ServerHttpProtocol,
    violations: &[Violation],
    stated_by: &StatedBy<'_>,
) -> Option<RtResponse> {
    let refused = stated_validation_exception(violations, stated_by)?;
    protocol
        .serialize_error(
            &refused,
            &SCHEMA_VALIDATION_EXCEPTION,
            VALIDATION_EXCEPTION_CODE,
            VALIDATION_EXCEPTION_STATUS,
        )
        .ok()
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each wrapped in
/// [`InModelledEnvelope`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(InModelledEnvelope::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// Every operation of this service, each served behind [`InModelledEnvelope`] and built
/// from the SAME shared engine the generated table's copy is built from, so a wrapped
/// operation reads and writes the one store.
///
/// Every operation, not only the ones a recording exercised: the refusal a modelled
/// constraint owes is the same refusal whichever operation declared the member, and
/// `ValidationException` is this service's common error, declared on all of them.
///
/// ONE of them stands behind a second seam as well — the operation whose input carries the
/// value set this service does not apply ([`super::unapplied_schema_type_set`]) — so that
/// judgement is compiled for the one operation it can decide rather than for all of them.
pub fn in_modelled_envelope<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    wrap_operations!(
        table,
        engine,
        batch_get_collaboration_analysis_template::BatchGetCollaborationAnalysisTemplate,
        batch_get_schema::BatchGetSchema,
        batch_get_schema_analysis_rule::BatchGetSchemaAnalysisRule,
        create_analysis_template::CreateAnalysisTemplate,
        create_collaboration::CreateCollaboration,
        create_collaboration_change_request::CreateCollaborationChangeRequest,
        create_configured_audience_model_association::CreateConfiguredAudienceModelAssociation,
        create_configured_table::CreateConfiguredTable,
        create_configured_table_analysis_rule::CreateConfiguredTableAnalysisRule,
        create_configured_table_association::CreateConfiguredTableAssociation,
        create_configured_table_association_analysis_rule::CreateConfiguredTableAssociationAnalysisRule,
        create_id_mapping_table::CreateIdMappingTable,
        create_id_namespace_association::CreateIdNamespaceAssociation,
        create_intermediate_table::CreateIntermediateTable,
        create_intermediate_table_analysis_rule::CreateIntermediateTableAnalysisRule,
        create_membership::CreateMembership,
        create_privacy_budget_template::CreatePrivacyBudgetTemplate,
        delete_analysis_template::DeleteAnalysisTemplate,
        delete_collaboration::DeleteCollaboration,
        delete_configured_audience_model_association::DeleteConfiguredAudienceModelAssociation,
        delete_configured_table::DeleteConfiguredTable,
        delete_configured_table_analysis_rule::DeleteConfiguredTableAnalysisRule,
        delete_configured_table_association::DeleteConfiguredTableAssociation,
        delete_configured_table_association_analysis_rule::DeleteConfiguredTableAssociationAnalysisRule,
        delete_id_mapping_table::DeleteIdMappingTable,
        delete_id_namespace_association::DeleteIdNamespaceAssociation,
        delete_intermediate_table::DeleteIntermediateTable,
        delete_intermediate_table_analysis_rule::DeleteIntermediateTableAnalysisRule,
        delete_member::DeleteMember,
        delete_membership::DeleteMembership,
        delete_privacy_budget_template::DeletePrivacyBudgetTemplate,
        disallow_intermediate_table::DisallowIntermediateTable,
        get_analysis_log_export::GetAnalysisLogExport,
        get_analysis_template::GetAnalysisTemplate,
        get_collaboration::GetCollaboration,
        get_collaboration_analysis_template::GetCollaborationAnalysisTemplate,
        get_collaboration_change_request::GetCollaborationChangeRequest,
        get_collaboration_configured_audience_model_association::GetCollaborationConfiguredAudienceModelAssociation,
        get_collaboration_id_namespace_association::GetCollaborationIdNamespaceAssociation,
        get_collaboration_privacy_budget_template::GetCollaborationPrivacyBudgetTemplate,
        get_configured_audience_model_association::GetConfiguredAudienceModelAssociation,
        get_configured_table::GetConfiguredTable,
        get_configured_table_analysis_rule::GetConfiguredTableAnalysisRule,
        get_configured_table_association::GetConfiguredTableAssociation,
        get_configured_table_association_analysis_rule::GetConfiguredTableAssociationAnalysisRule,
        get_id_mapping_table::GetIdMappingTable,
        get_id_namespace_association::GetIdNamespaceAssociation,
        get_intermediate_table::GetIntermediateTable,
        get_intermediate_table_analysis_rule::GetIntermediateTableAnalysisRule,
        get_membership::GetMembership,
        get_privacy_budget_template::GetPrivacyBudgetTemplate,
        get_protected_job::GetProtectedJob,
        get_protected_query::GetProtectedQuery,
        get_schema::GetSchema,
        get_schema_analysis_rule::GetSchemaAnalysisRule,
        list_analysis_log_exports::ListAnalysisLogExports,
        list_analysis_templates::ListAnalysisTemplates,
        list_collaboration_analysis_templates::ListCollaborationAnalysisTemplates,
        list_collaboration_change_requests::ListCollaborationChangeRequests,
        list_collaboration_configured_audience_model_associations::ListCollaborationConfiguredAudienceModelAssociations,
        list_collaboration_id_namespace_associations::ListCollaborationIdNamespaceAssociations,
        list_collaboration_privacy_budget_templates::ListCollaborationPrivacyBudgetTemplates,
        list_collaboration_privacy_budgets::ListCollaborationPrivacyBudgets,
        list_collaborations::ListCollaborations,
        list_configured_audience_model_associations::ListConfiguredAudienceModelAssociations,
        list_configured_table_associations::ListConfiguredTableAssociations,
        list_configured_tables::ListConfiguredTables,
        list_id_mapping_tables::ListIdMappingTables,
        list_id_namespace_associations::ListIdNamespaceAssociations,
        list_intermediate_table_versions::ListIntermediateTableVersions,
        list_intermediate_tables::ListIntermediateTables,
        list_members::ListMembers,
        list_memberships::ListMemberships,
        list_privacy_budget_templates::ListPrivacyBudgetTemplates,
        list_privacy_budgets::ListPrivacyBudgets,
        list_protected_jobs::ListProtectedJobs,
        list_protected_queries::ListProtectedQueries,
        list_tags_for_resource::ListTagsForResource,
        populate_id_mapping_table::PopulateIdMappingTable,
        populate_intermediate_table::PopulateIntermediateTable,
        preview_privacy_impact::PreviewPrivacyImpact,
        start_analysis_log_export::StartAnalysisLogExport,
        start_protected_job::StartProtectedJob,
        start_protected_query::StartProtectedQuery,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_analysis_template::UpdateAnalysisTemplate,
        update_collaboration::UpdateCollaboration,
        update_collaboration_change_request::UpdateCollaborationChangeRequest,
        update_configured_audience_model_association::UpdateConfiguredAudienceModelAssociation,
        update_configured_table::UpdateConfiguredTable,
        update_configured_table_analysis_rule::UpdateConfiguredTableAnalysisRule,
        update_configured_table_association::UpdateConfiguredTableAssociation,
        update_configured_table_association_analysis_rule::UpdateConfiguredTableAssociationAnalysisRule,
        update_id_mapping_table::UpdateIdMappingTable,
        update_id_namespace_association::UpdateIdNamespaceAssociation,
        update_intermediate_table::UpdateIntermediateTable,
        update_intermediate_table_analysis_rule::UpdateIntermediateTableAnalysisRule,
        update_membership::UpdateMembership,
        update_privacy_budget_template::UpdatePrivacyBudgetTemplate,
        update_protected_job::UpdateProtectedJob,
        update_protected_query::UpdateProtectedQuery,
    );
    // The one operation that also stands behind the seam for the modelled value set this
    // service does not apply: it is the only one whose input carries that member, so the
    // judgement and the steps that serve a request past the walk are compiled for it alone
    // (see [`super::unapplied_schema_type_set`]).
    table.add_operation(
        stringify!(ListSchemas),
        ::std::boxed::Box::new(super::unapplied_schema_type_set::ServedPastTheWalk::new(
            crate::ops::list_schemas::ListSchemas::new(Arc::clone(engine)),
            InModelledEnvelope::new(crate::ops::list_schemas::ListSchemas::new(Arc::clone(engine))),
        )) as ::std::boxed::Box<dyn ErasedOperation>,
    );
    table
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::state::test_emulator::{at, error_code, error_message, Emulator};

    /// One violation of `kind` at `path`, for a value the request carried.
    fn broke(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some("3".to_owned()),
            sensitive: false,
        }
    }

    /// RULE: a `fieldList` entry names the input PARAMETER the constraint is declared on —
    /// the leaf member of the violation's path, with no collection position or step. The
    /// rows span the positions this model's constrained members sit at: a top-level member,
    /// a member of a nested structure, a member reached through a union, a list member whose
    /// own bound failed, an element of such a list, a member of an element, and a map entry.
    #[test]
    fn a_field_list_entry_names_the_leaf_member() {
        let rows: [(&str, &str); 7] = [
            ("membershipIdentifier", "membershipIdentifier"),
            ("jobParameters.analysisTemplateArn", "analysisTemplateArn"),
            ("computeConfiguration.worker.number", "number"),
            ("allowedColumns", "allowedColumns"),
            ("allowedColumns.2.member", "allowedColumns"),
            ("members.1.member.accountId", "accountId"),
            ("tags.team.member", "tags"),
        ];
        for (path, expected) in rows {
            let named = field_name(path);
            assert_eq!(
                named, expected,
                "case {path:?}: expected the entry to name {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: the body carries all three modelled members — the sentence inside this API's
    /// opening, the reason naming the failure's class, and one entry per offending member.
    #[test]
    fn a_refusal_body_carries_the_message_reason_and_field_list() {
        let refused = constraint_validation_exception(&[broke(
            "computeConfiguration.worker.number",
            ViolationKind::MinValue("4".to_owned()),
        )])
        .expect("one violation is a refusal");
        assert_eq!(
            refused.message.as_deref(),
            Some(
                "The following request parameter is invalid: Value '3' at \
                 'computeConfiguration.worker.number' failed to satisfy constraint: Member \
                 must have value greater than or equal to 4."
            ),
            "the sentence must open with this API's fixed text and close with a period, got {:?}",
            refused.message
        );
        assert_eq!(
            refused.reason.as_deref(),
            Some("FIELD_VALIDATION_FAILED"),
            "a member-constraint failure is a field validation failure, got {:?}",
            refused.reason
        );
        let reported: Vec<(&str, &str)> = refused
            .field_list
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|entry| (entry.name.as_str(), entry.message.as_str()))
            .collect();
        assert_eq!(
            reported,
            vec![(
                "number",
                "Value '3' at 'computeConfiguration.worker.number' failed to satisfy \
                 constraint: Member must have value greater than or equal to 4"
            )],
            "expected one entry naming the member and restating its clause, got {reported:?}"
        );
    }

    /// RULE: every offending member gets its own entry, an entry repeated identically is
    /// stated once, and the sentence states exactly those entries' clauses — in the PLURAL,
    /// bracketed form, because more than one field violation is reported. The entries are in
    /// the order the validator's own table holds them ([`super::super::stated_order`] pins
    /// that order), which is not the order the walk collected them in.
    #[test]
    fn every_offending_member_is_reported() {
        let refused = constraint_validation_exception(&[
            broke("maxResults", ViolationKind::MinValue("1".to_owned())),
            broke("membershipIdentifier", ViolationKind::MinLength(36)),
            broke("maxResults", ViolationKind::MinValue("1".to_owned())),
        ])
        .expect("three violations are a refusal");
        let names: Vec<&str> = refused
            .field_list
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["membershipIdentifier", "maxResults"],
            "expected one entry per distinct offending member, got {names:?}"
        );
        let message = refused.message.unwrap_or_default();
        assert_eq!(
            message,
            "The following request parameters are invalid: [Value '3' at \
             'membershipIdentifier' failed to satisfy constraint: Member must have length \
             greater than or equal to 36, Value '3' at 'maxResults' failed to satisfy \
             constraint: Member must have value greater than or equal to 1].",
            "expected the reported entries' clauses in the plural sentence, got {message:?}"
        );
    }

    /// RULE: ONE field violation is stated in the singular sentence and two or more in the
    /// plural, bracketed one, whatever the violations are about.
    ///
    /// The rows span what the rule generalises over: how many violations one request earns,
    /// whether they are about one member or several, and whether two of them state the
    /// identical entry — which is ONE field violation however many elements earned it.
    #[test]
    fn the_sentence_is_plural_for_more_than_one_field_violation() {
        // (case, the violations, the sentence)
        let rows: [(&str, Vec<Violation>, &str); 4] = [
            (
                "one member over one bound",
                vec![broke("maxResults", ViolationKind::MaxValue("100".to_owned()))],
                "The following request parameter is invalid: Value '3' at 'maxResults' failed \
                 to satisfy constraint: Member must have value less than or equal to 100.",
            ),
            (
                "one member outside two of its requirements",
                vec![
                    broke("name", ViolationKind::MinLength(1)),
                    broke("name", ViolationKind::Pattern("^[0-9a-zA-Z_]+$".to_owned())),
                ],
                "The following request parameters are invalid: [Value '3' at 'name' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 [0-9a-zA-Z_]+, Value '3' at 'name' failed to satisfy constraint: Member must \
                 have length greater than or equal to 1].",
            ),
            (
                "two members, each outside one requirement",
                vec![
                    broke("maxResults", ViolationKind::MinValue("1".to_owned())),
                    broke("membershipIdentifier", ViolationKind::MinLength(36)),
                ],
                "The following request parameters are invalid: [Value '3' at \
                 'membershipIdentifier' failed to satisfy constraint: Member must have length \
                 greater than or equal to 36, Value '3' at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1].",
            ),
            (
                "two violations stating the identical entry",
                vec![
                    broke("maxResults", ViolationKind::MinValue("1".to_owned())),
                    broke("maxResults", ViolationKind::MinValue("1".to_owned())),
                ],
                "The following request parameter is invalid: Value '3' at 'maxResults' failed \
                 to satisfy constraint: Member must have value greater than or equal to 1.",
            ),
        ];
        for (case, violations, expected) in rows {
            let refused = constraint_validation_exception(&violations)
                .expect("a violation is a refusal");
            let message = refused.message.unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: a `@pattern` is advertised as the expression the WHOLE value has to satisfy:
    /// the model's text without the `^`/`$` pair it writes around it, with every end the
    /// model leaves OPEN spelled as the unconstrained run that end admits. The rows span what
    /// the rendering generalises over: an expression wrapped in both anchors, one anchored at
    /// one end only, one carrying no anchor at all, and one that anchors only INSIDE itself.
    #[test]
    fn a_pattern_is_quoted_as_the_whole_value_expression() {
        // The bucket expression's ends are both open, so the rendering spells each of them
        // with the run it admits.
        let bucket_stated = format!(
            ".*{}.*",
            crate::service::modelled_patterns::S3_BUCKET_NAME
        );
        let rows: [(&str, &str); 4] = [
            // `AnalysisTemplateArn`'s pattern, as `smithy_query(query="shape",
            // shape="ProtectedJobParameters")` reports it.
            (
                r"^arn:aws[-a-z]*:cleanrooms:[\w]{2}-[\w]{4,9}-[\d]:[\d]{12}:membership/[\d\w-]+/analysistemplate/[\d\w-]+$",
                r"arn:aws[-a-z]*:cleanrooms:[\w]{2}-[\w]{4,9}-[\d]:[\d]{12}:membership/[\d\w-]+/analysistemplate/[\d\w-]+",
            ),
            ("^[0-9a-f]{8}", "[0-9a-f]{8}.*"),
            (r"[\d]{12}", r".*[\d]{12}.*"),
            // The bucket expression, as `smithy_query(query="shape",
            // shape="ProtectedQueryS3OutputConfiguration")` reports it: anchored at neither
            // end of its text.
            (
                crate::service::modelled_patterns::S3_BUCKET_NAME,
                &bucket_stated,
            ),
        ];
        for (declared, expected) in rows {
            let stated = as_stated(
                &broke("member", ViolationKind::Pattern(declared.to_owned())),
                &Collections::new(),
            );
            let expected_clause = format!(
                "Value '3' at 'member' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: {expected}"
            );
            assert_eq!(
                stated.message(),
                expected_clause,
                "case {declared:?}: expected {expected_clause:?}, got {:?}",
                stated.message()
            );
        }
    }

    /// RULE: a value outside an enumerated type's set is reported as having MISSED that
    /// set, with the values the set holds left unstated, in both the sentence and the
    /// `fieldList` entry.
    ///
    /// The rows span what that generalises over: how many values the type declares, and
    /// where the member sits.
    #[test]
    fn an_enum_refusal_states_that_the_value_set_was_missed() {
        let rows: [(&str, &str, &[&str]); 3] = [
            // `ChangeRequestStatus`, as `smithy_query(query="shape",
            // shape="ChangeRequestStatus")` reports it.
            (
                "status",
                "FINISHED",
                &["PENDING", "APPROVED", "CANCELLED", "DENIED", "COMMITTED"],
            ),
            // `MembershipQueryLogStatus`.
            ("queryLogStatus", "VERBOSE", &["ENABLED", "DISABLED"]),
            // An enumerated member of a nested structure.
            ("computeConfiguration.worker.type", "CR.64X", &["CR.1X"]),
        ];
        for (path, sent, declared) in rows {
            let reported = Violation {
                path: path.to_owned(),
                kind: ViolationKind::EnumValue(
                    declared.iter().map(|value| (*value).to_owned()).collect(),
                ),
                value: Some(sent.to_owned()),
                sensitive: false,
            };
            let refused = constraint_validation_exception(std::slice::from_ref(&reported))
                .expect("one violation is a refusal");
            let expected = format!(
                "Value '{sent}' at '{path}' failed to satisfy constraint: Member is not a \
                 valid entry in the enum value set"
            );
            let entries = refused.field_list.clone().unwrap_or_default();
            let stated: Vec<&str> = entries.iter().map(|entry| entry.message.as_str()).collect();
            assert_eq!(
                stated,
                vec![expected.as_str()],
                "case {path:?}: expected the membership sentence, got {stated:?}"
            );
            let message = refused.message.unwrap_or_default();
            assert_eq!(
                message,
                format!("{INVALID_PARAMETER_OPENING}{expected}{SENTENCE_CLOSE}"),
                "case {path:?}: expected that sentence inside this API's envelope, got \
                 {message:?}"
            );
            for value in declared {
                assert!(
                    !message.contains(value),
                    "case {path:?}: the refusal must not publish the admissible value \
                     {value:?}, got {message:?}"
                );
            }
        }
    }

    /// RULE: a `@length` clause about a COLLECTION quotes the collection the request
    /// carried, whatever its elements are — the one the collecting walk rendered, an empty
    /// list as `[]`, an empty map as `{}` — and a clause about a scalar keeps the value the
    /// walk stored.
    #[test]
    fn a_collection_length_clause_quotes_the_collection() {
        // The rendering the collecting walk handed over for the member that carried a list
        // of STRUCTURES, which has no scalar form of its own.
        let structures = "[SchemaAnalysisRuleRequest(name=a, type=AGGREGATION), \
                          SchemaAnalysisRuleRequest(name=b, type=LIST)]";
        let rendered = Collections::from([(
            "schemaAnalysisRuleRequests".to_owned(),
            structures.to_owned(),
        )]);
        // (case, the member, the value the walk stored, the bound broken, the value quoted)
        let rows: [(&str, &str, &str, ViolationKind, &str); 5] = [
            (
                "an empty list under its floor",
                "names",
                "0 items",
                ViolationKind::MinLength(1),
                "[]",
            ),
            (
                "an empty map under its floor",
                "tags",
                "0 entries",
                ViolationKind::MinLength(1),
                "{}",
            ),
            (
                "a list the walk already quoted",
                "names",
                "[a, b]",
                ViolationKind::MaxLength(1),
                "[a, b]",
            ),
            (
                "a string under its floor, which is no collection",
                "membershipIdentifier",
                "ab",
                ViolationKind::MinLength(36),
                "ab",
            ),
            (
                "a list of structures over its ceiling",
                "schemaAnalysisRuleRequests",
                "2 items",
                ViolationKind::MaxLength(1),
                structures,
            ),
        ];
        for (case, member, stored, kind, quoted) in rows {
            let reported = Violation {
                path: member.to_owned(),
                kind: kind.clone(),
                value: Some(stored.to_owned()),
                sensitive: false,
            };
            let clause = stated_clause(
                &reported,
                &StatedBy {
                    collections: &rendered,
                    declaring: &[],
                },
            );
            let expected = format!(
                "Value '{quoted}' at '{member}' failed to satisfy constraint: {}",
                service_common::validation_message::requirement(kind)
            );
            assert_eq!(
                clause, expected,
                "case {case:?}: expected {expected:?}, got {clause:?}"
            );
        }
    }

    /// The membership every association below is created under, in a collaboration whose
    /// creator may query.
    async fn given_membership(emulator: &Emulator, name: &str) -> String {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "role-arn-owner",
                    "creatorMemberAbilities": ["CAN_QUERY"],
                    "members": [],
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateCollaboration answered {collaboration}"
        );
        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": at(&collaboration, "/collaboration/id"),
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateMembership answered {membership}"
        );
        at(&membership, "/membership/id").to_string()
    }

    /// A configured table to associate. Nothing of its dataset is staged, so its column
    /// list stands as sent.
    async fn given_configured_table(emulator: &Emulator, name: &str) -> String {
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                "/configuredTables",
                Some(json!({
                    "name": name,
                    "tableReference": {
                        "glue": { "tableName": name, "databaseName": "role_arn_db" },
                    },
                    "allowedColumns": ["shopper"],
                    "analysisMethod": "DIRECT_QUERY",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup {name:?}: CreateConfiguredTable answered {created}"
        );
        at(&created, "/configuredTable/id").to_string()
    }

    /// A `roleArn` of exactly `length` characters in the published `RoleArn` syntax
    /// (`arn:aws:iam::<account>:role/<path>`), so the only thing a refusal of it can be
    /// about is its LENGTH. The role path is padded to make the value long; where `length`
    /// leaves no room for this account's own 12-digit id and a path, the account segment is
    /// the padded one instead — the model's pattern admits an account of any length, and a
    /// value refused for its length is refused before any role is resolved.
    fn role_arn_of_length(length: usize) -> String {
        let fixed = "arn:aws:iam::".len() + ":role/".len();
        assert!(
            length > fixed + 1,
            "a {length}-character role ARN cannot hold the {fixed} fixed characters and a path"
        );
        let account = crate::state::caller_account_id();
        if length > fixed + account.len() {
            return format!(
                "arn:aws:iam::{account}:role/{}",
                "p".repeat(length - fixed - account.len())
            );
        }
        format!(
            "arn:aws:iam::{}:role/p",
            "0".repeat(length - fixed - 1)
        )
    }

    /// `POST /memberships/{membershipIdentifier}/configuredTableAssociations`.
    async fn create_association(
        emulator: &Emulator,
        membership_id: &str,
        configured_table_id: &str,
        name: &str,
        role_arn: &str,
    ) -> (u16, serde_json::Value) {
        emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/configuredTableAssociations"),
                Some(json!({
                    "configuredTableIdentifier": configured_table_id,
                    "name": name,
                    "roleArn": role_arn,
                })),
            )
            .await
    }

    /// RULE: a member whose modelled `@length` this service checks in the HANDLER rather
    /// than at the request boundary is refused in the SAME envelope as every other member's
    /// — this API's "invalid request parameter" sentence, with the framework's own clause
    /// naming the member, the value the request carried and the bound it broke, inside it —
    /// and never in the framework's generic aggregate form. `roleArn` is that member on both
    /// configured-table-association operations (the published `RoleArn` syntax is not what
    /// Clean Rooms refuses a role on, so the boundary checks it for neither), and the bound
    /// it keeps is the modelled `@length` min 32 / max 512.
    ///
    /// The rows span the class: each published bound, one character past each of them, and
    /// the create and the update that both declare the member.
    #[tokio::test]
    async fn a_handler_checked_length_is_refused_in_this_services_envelope() {
        // (case, the value's length, the bound clause a refusal states, or None when the
        // length is admissible)
        let rows: [(&str, usize, Option<&str>); 4] = [
            (
                "one character under the floor",
                31,
                Some("greater than or equal to 32"),
            ),
            ("the floor itself", 32, None),
            ("the ceiling itself", 512, None),
            (
                "one character past the ceiling",
                513,
                Some("less than or equal to 512"),
            ),
        ];

        let emulator = Emulator::new();
        let membership_id = given_membership(&emulator, "role-arn-collab").await;
        for (index, (case, length, bound)) in rows.into_iter().enumerate() {
            let role_arn = role_arn_of_length(length);
            assert_eq!(
                role_arn.len(),
                length,
                "case {case:?}: the value under test must be {length} characters"
            );
            let configured_table_id =
                given_configured_table(&emulator, &format!("role_arn_table_{index}")).await;
            let name = format!("role_arn_alias_{index}");
            let (status, answered) = create_association(
                &emulator,
                &membership_id,
                &configured_table_id,
                &name,
                &role_arn,
            )
            .await;

            let Some(bound) = bound else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a value inside the bound is accepted, got {status} with \
                     {answered}"
                );
                let association_id = at(&answered, "/configuredTableAssociation/id").to_string();
                let (status, read) = emulator
                    .cleanrooms(
                        "GET",
                        &format!(
                            "/memberships/{membership_id}/configuredTableAssociations/\
                             {association_id}"
                        ),
                        None,
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: GetConfiguredTableAssociation answered {status} with {read}"
                );
                assert_eq!(
                    at(&read, "/configuredTableAssociation/roleArn"),
                    role_arn,
                    "case {case:?}: the read must report the stored role, got {read}"
                );
                continue;
            };

            let expected = format!(
                "The following request parameter is invalid: Value '{role_arn}' at 'roleArn' \
                 failed to satisfy constraint: Member must have length {bound}."
            );
            assert_eq!(
                status, 400,
                "case {case:?}: a value outside the bound is refused, got {status} with \
                 {answered}"
            );
            assert_eq!(
                error_code(&answered),
                VALIDATION_EXCEPTION_CODE,
                "case {case:?}: expected the modelled code, got {answered}"
            );
            assert_eq!(
                error_message(&answered),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                error_message(&answered)
            );
            assert_eq!(
                at(&answered, "/fieldList/0/name"),
                "roleArn",
                "case {case:?}: the refusal must name the member it is about, got {answered}"
            );

            // The UPDATE of an existing association states the same member's refusal the
            // same way, and stores nothing.
            let (status, created) = create_association(
                &emulator,
                &membership_id,
                &configured_table_id,
                &name,
                &role_arn_of_length(64),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the association the update addresses must exist, got {status} \
                 with {created}"
            );
            let association_id = at(&created, "/configuredTableAssociation/id").to_string();
            let stored = at(&created, "/configuredTableAssociation/roleArn").to_string();
            let path = format!(
                "/memberships/{membership_id}/configuredTableAssociations/{association_id}"
            );
            let (status, refused) = emulator
                .cleanrooms("PATCH", &path, Some(json!({ "roleArn": role_arn })))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: the update is refused too, got {status} with {refused}"
            );
            assert_eq!(
                error_message(&refused),
                expected,
                "case {case:?}: expected {expected:?} from the update, got {:?}",
                error_message(&refused)
            );
            let (status, read) = emulator.cleanrooms("GET", &path, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetConfiguredTableAssociation answered {status} with {read}"
            );
            assert_eq!(
                at(&read, "/configuredTableAssociation/roleArn"),
                stored,
                "case {case:?}: a refused update must leave the stored role alone, got {read}"
            );
        }
    }

    /// A request that broke no rule is no refusal.
    #[test]
    fn no_violation_is_no_refusal() {
        assert!(
            constraint_validation_exception(&[]).is_none(),
            "no violation must state no refusal"
        );
        assert_eq!(
            refused_constraint(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
    }
}
