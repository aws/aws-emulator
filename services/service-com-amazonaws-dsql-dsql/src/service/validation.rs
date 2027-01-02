// SPDX-License-Identifier: CC0-1.0

//! How this service states a request it refused before any handler ran: a member
//! outside a modelled constraint, a `@required` member absent, or a value no
//! modelled type can be read from.
//!
//! # The rule
//!
//! Every such refusal is HTTP 400 with the service's OWN modelled
//! `ValidationException` — the error the model binds to every operation
//! (`smithy_query(query="digest")` reports `common_errors: [AccessDeniedException,
//! InternalServerException, ThrottlingException, ValidationException]`) — so the body
//! carries that shape's members: the `@required` `message`, the `@required` `reason`
//! drawn from `ValidationExceptionReason`, and `fieldList` naming each member that
//! failed (`smithy_query(query="shape", shape="ValidationException")`). A `@required`
//! member of a modelled error shape is never absent from a response, so a client that
//! branches on `reason` always has one to read — the same body the handler-side
//! refusals of this service already build through [`crate::state::invalid_member_value`].
//!
//! The framework's own pre-dispatch renderer gets the status (400) and the wire code
//! (`ValidationException`) right and the BODY wrong: its only seam,
//! `Service::override_refusal`, can choose a code and a sentence and nothing else, so
//! the rendered body is `message` alone. [`modeled_refusal`] therefore states the
//! refusal itself, from the framework's own deserializer and constraint walk, and
//! serializes it through the model's `ValidationException` schema. `super`'s
//! `InModelledEnvelope` is what puts it in front of every operation.
//!
//! # Bundled constraint reports
//!
//! A constraint declared on the TEXT inside a collection — a map's keys or values, a
//! list's elements — is reported against the COLLECTION MEMBER, with every constraint
//! that shape declares listed together in brackets, rather than against the entry that
//! carried the value ([`tag_text_violation`], [`bundled_requirement`]). One offending
//! entry is therefore one report however many entries carry it, and the report tells the
//! caller the whole rule the text has to satisfy.
//!
//! # The refusals that are NOT a `ValidationException`
//!
//! Two classes of bad request BODY are not member-level constraint failures, and Aurora
//! DSQL answers both [`BAD_REQUEST_CODE`] — an error its REST frontend answers before any
//! operation's own errors are reachable, so there is no modelled shape to serialize: a
//! tag map carrying more entries than `TagMap` admits ([`BAD_REQUEST_MESSAGE`]), which
//! [`refusal_for`] declines so that the framework's refusal path, worded by `super`'s
//! `override_refusal` from these same helpers, answers it; and caller-supplied tag TEXT
//! carrying a character the tag character set excludes, which the ARN-addressed TAGGING
//! frontend ([`TAGGING_FRONTEND_OPERATIONS`]) — and only that frontend — states with one
//! fixed sentence naming the characters a tag may carry ([`TAG_CHARACTER_SET_MESSAGE`]).
//! An operation that takes caller tags in its OWN request body reports that same text as
//! the member-level constraint failure it is, so the surface the request reached is what
//! chooses between the two.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::SerdeError;
use ::aws_smithy_schema_server::constraints;
use smithy_server_runtime::{
    DeserializableStruct, Operation, Refused, ServerHttpProtocol, Violation, ViolationKind,
};

use crate::ops::types::{ValidationException, ValidationExceptionField, SCHEMA_VALIDATION_EXCEPTION};

/// `TagMap`'s modelled maximum entry count (`smithy_query(query="shape",
/// shape="TagMap")`: `@length(min: 0, max: 200)`), read from the one place this
/// crate spells that bound. A request carrying more tags than this is a bad
/// request BODY, not a member-level constraint failure — see [`refused_for`].
const TAG_MAP_MAX_ENTRIES: i64 = crate::state::MAX_TAGS_PER_RESOURCE as i64;

/// The member every `TagMap` in this service is bound to (`tags` on
/// `CreateCluster`, `CreateStream` and `TagResource`:
/// `smithy_query(query="operation", operation="CreateCluster,CreateStream,TagResource")`).
const TAG_MAP_MEMBER: &str = "tags";

/// The error code Aurora DSQL refuses a malformed request body with, and the
/// sentence it carries. Not a modelled shape: the service's REST frontend
/// answers it before any operation's own errors are reachable.
pub(super) const BAD_REQUEST_CODE: &str = crate::state::BAD_REQUEST_CODE;
/// See [`BAD_REQUEST_CODE`].
const BAD_REQUEST_MESSAGE: &str = "Invalid request body";

/// The sentence the ARN-addressed tagging frontend refuses caller-supplied tag TEXT
/// carrying a character outside the tag character set with.
///
/// Fixed text for the whole class: it names no member, echoes no key, no value and no
/// limit, and ends by enumerating the special characters `TagKey` and `TagValue`'s
/// pattern admits beside letters, digits and the space
/// (`smithy_query(query="shape", shape="TagKey,TagValue")`:
/// `@pattern("^[a-zA-Z0-9_.:/=+\\-@ ]*$")`), so nothing of the request appears in it.
pub(crate) const TAG_CHARACTER_SET_MESSAGE: &str = "Tags can only contain letters, numbers, \
     spaces, and the following special characters: _ . : / = + - @";

/// The operations the ARN-addressed tagging surface serves: the ones the model binds to
/// `/tags/{resourceArn}` (`smithy_query(query="digest")`: `ListTagsForResource` GET,
/// `TagResource` POST, `UntagResource` DELETE).
///
/// Caller-supplied tag text reaches this service through two surfaces — these, and the
/// `tags` member of an operation that creates a resource (`CreateCluster`,
/// `CreateStream`) — and they refuse text outside the tag character set differently:
/// this one with [`TAG_CHARACTER_SET_MESSAGE`] under [`BAD_REQUEST_CODE`], a create with
/// the modelled constraint report, which is what each surface's recorded reply carries.
const TAGGING_FRONTEND_OPERATIONS: [&str; 3] =
    ["ListTagsForResource", "TagResource", "UntagResource"];

/// Whether `operation` is served by the ARN-addressed tagging surface. See
/// [`TAGGING_FRONTEND_OPERATIONS`].
pub(crate) fn is_tagging_frontend(operation: &str) -> bool {
    TAGGING_FRONTEND_OPERATIONS.contains(&operation)
}

/// The wire error code of `com.amazonaws.dsql#ValidationException` — the shape name,
/// which is what an SDK matches a restJson1 error on.
pub(super) const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// The HTTP status that shape's `@httpError` declares
/// (`smithy_query(query="shape", shape="ValidationException")`).
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The `ValidationExceptionReason` for a value the member's modelled TYPE could not be
/// read from: nothing was parsed, so no constraint is named. Source for the value set:
/// `smithy_query(query="shape", shape="ValidationExceptionReason")` — `unknownOperation`,
/// `cannotParse`, `fieldValidationFailed`, `deletionProtectionEnabled`, `other`.
const REASON_CANNOT_PARSE: &str = "cannotParse";

/// How this service states a set of constraint violations.
///
/// Two refusals, told apart by WHAT failed:
///
/// * a tag map over [`TAG_MAP_MAX_ENTRIES`] is a bad request body, so the answer
///   is [`BAD_REQUEST_CODE`] with [`BAD_REQUEST_MESSAGE`] — the whole batch is
///   refused and none of it is applied;
/// * everything else is a `ValidationException` whose message is the AWS
///   envelope built from the member and its modelled constraint. DSQL's
///   construction states the requirement ONLY: it does not echo the rejected
///   value back to the caller, and it quotes a `@pattern` as modelled minus the
///   `^`/`$` anchors.
///
/// This is the CODE-and-sentence half of a refusal, which is all the framework's own
/// renderer can carry. The body a modelled `ValidationException` owes besides the
/// sentence is built by [`refusal_for`], and the two are worded from these same
/// helpers so the paths cannot disagree. The tagging frontend's refusal of text
/// outside the tag character set is not stated here: a [`Refusal`] names no operation,
/// and that class belongs to one surface, so [`refusal_for`] — which knows the
/// operation — answers it and this path is never reached for it.
pub(super) fn refused_for(violations: &[Violation]) -> Refused {
    if violations.iter().any(is_tag_map_overflow) {
        return Refused {
            code: BAD_REQUEST_CODE.to_string(),
            message: BAD_REQUEST_MESSAGE.to_string(),
        };
    }
    Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: validation_envelope(violations),
    }
}

/// Whether `violation` is a tag map carrying more entries than `TagMap` allows.
fn is_tag_map_overflow(violation: &Violation) -> bool {
    violation.path.rsplit('.').next() == Some(TAG_MAP_MEMBER)
        && matches!(violation.kind, ViolationKind::MaxLength(max) if max == TAG_MAP_MAX_ENTRIES)
}

/// Which caller-supplied tag TEXT a constraint violation is about: the shape whose
/// constraints the text had to satisfy, and the collection it arrived in, which is
/// what a bundled report frames it as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TagText {
    /// A KEY of a `TagMap`, which targets `TagKey`.
    MapKey,
    /// A VALUE of a `TagMap`, which targets `TagValue`.
    MapValue,
    /// An element of a `TagKeyList`, which targets `TagKey`.
    ListElement,
}

/// Which tag text `violation` is about, with the member it arrived in, or `None`
/// when it is not about tag text at all.
///
/// The two members that carry caller-supplied tag text are the `tags` map and the
/// `tagKeys` list, and the walk reports a constraint of the text INSIDE one of them
/// at a path that steps into the collection (`tags.<key>`, `tagKeys.<n>.member`),
/// while a bound on the collection ITSELF (its entry or element count) is reported at
/// the bare member — so a path with no step into the collection is not tag text. The
/// walk reaches a map's VALUES (codegen captures a map's value constraints, not its
/// keys) and a list's elements; a map's KEYS are checked by the handlers, which word
/// the refusal from [`tags_outside_their_constraints`].
fn tag_text_violation(violation: &Violation) -> Option<(&str, TagText)> {
    if !matches!(
        violation.kind,
        ViolationKind::Pattern(_) | ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) {
        return None;
    }
    let (member, _inside) = violation.path.split_once('.')?;
    match member {
        TAG_MAP_MEMBER => Some((member, TagText::MapValue)),
        crate::state::TAG_KEYS_MEMBER => Some((member, TagText::ListElement)),
        _ => None,
    }
}

/// Whether `violation` is caller-supplied tag TEXT carrying a character the tag
/// character set excludes.
///
/// The tag shapes declare that character set as their `@pattern` and declare no other
/// pattern, so a pattern violation of the text inside one of the two tag collections is
/// exactly this class, whichever half of an entry or which element carried it.
fn is_outside_the_tag_character_set(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::Pattern(_)) && tag_text_violation(violation).is_some()
}

/// How a bundled report frames the constraints of the text inside a collection: a
/// map's keys and its values are named apart, and a list names its element.
fn report_frame(text: TagText) -> &'static str {
    match text {
        TagText::MapKey => "Map keys must satisfy constraint",
        TagText::MapValue => "Map value must satisfy constraint",
        TagText::ListElement => "Member must satisfy constraint",
    }
}

/// Every constraint the shape behind `text` declares, bundled as one requirement: the
/// maximum length, the minimum length and the pattern, in that order, bracketed and
/// comma-separated.
///
/// The bounds and the pattern are the ones the model declares, read from the one place
/// this crate spells them (`crate::state`'s tag constraints), so the report states the
/// rule the caller has to satisfy rather than anything about the value sent.
fn bundled_requirement(text: TagText) -> String {
    let (min, max) = match text {
        TagText::MapValue => (
            crate::state::TAG_VALUE_MIN_LENGTH,
            crate::state::TAG_VALUE_MAX_LENGTH,
        ),
        TagText::MapKey | TagText::ListElement => (
            crate::state::TAG_KEY_MIN_LENGTH,
            crate::state::TAG_KEY_MAX_LENGTH,
        ),
    };
    let declared = [
        ViolationKind::MaxLength(max as i64),
        ViolationKind::MinLength(min as i64),
        ViolationKind::Pattern(crate::state::TAG_TEXT_PATTERN.to_string()),
    ];
    let requirements: Vec<String> = declared
        .iter()
        .filter_map(requirement_for)
        .collect();
    format!("{}: [{}]", report_frame(text), requirements.join(", "))
}

/// How this service refuses caller-supplied tag text it cannot hold, for the handlers
/// that check that text themselves.
///
/// One refusal, carrying the modelled body every surface of this service can state it
/// with, plus which SURFACE the request reached: only the ARN-addressed tagging
/// frontend words text outside the tag character set with its own fixed sentence
/// ([`TAG_CHARACTER_SET_MESSAGE`]), so the handler picks its own wording with
/// [`TagTextRefusal::into_tagging_frontend_error`] or
/// [`TagTextRefusal::into_modeled_error`].
#[derive(Debug)]
pub(crate) struct TagTextRefusal {
    /// The member-level constraint failure the text is, reported as the bundled
    /// constraint report for each half that failed.
    modeled: ValidationException,
    /// Whether any of the text carried a character the tag character set excludes.
    outside_the_character_set: bool,
}

impl TagTextRefusal {
    /// This refusal as an operation that takes caller tags in its OWN request body
    /// states it: every half is the member-level constraint failure it is, so the
    /// operation's modelled `ValidationException` — whose variant `modeled` names —
    /// with the bundled constraint report, whichever constraint the text left.
    pub(crate) fn into_modeled_error<E>(
        self,
        modeled: impl FnOnce(ValidationException) -> E,
    ) -> crate::scaffolded::Scaffolded<E> {
        crate::scaffolded::Scaffolded::Modeled(modeled(self.modeled))
    }

    /// This refusal as the ARN-addressed tagging frontend states it: text carrying a
    /// character the tag character set excludes is that frontend's own refusal, with
    /// its code and its one fixed sentence, while text that merely left a declared
    /// length bound is the modelled report [`Self::into_modeled_error`] states.
    pub(crate) fn into_tagging_frontend_error<E>(
        self,
        modeled: impl FnOnce(ValidationException) -> E,
    ) -> crate::scaffolded::Scaffolded<E> {
        if self.outside_the_character_set {
            return crate::scaffolded::Scaffolded::bad_request(TAG_CHARACTER_SET_MESSAGE);
        }
        self.into_modeled_error(modeled)
    }
}

/// The refusal for caller-supplied tag text that left the constraints its shape
/// declares, or `None` when none of it did.
///
/// `failed` names the halves of an entry whose text left ANY constraint its shape
/// declares, which is what the bundled constraint report is built from, and
/// `outside_the_character_set` whether any of that text left the character set in
/// particular — the one class a surface may word differently. The character set is
/// decided over the whole request rather than per half, because the sentence for that
/// class says nothing about a member; the walk states it the same way, reporting every
/// violation of one value together.
///
/// Reachable from the rest of the crate because the walk does not reach a map's KEYS:
/// the handlers that accept tags check them and word the refusal from here, so a
/// request carrying a key the service cannot hold is refused exactly as one carrying
/// such a value is.
pub(crate) fn tags_outside_their_constraints(
    member: &str,
    failed: &[TagText],
    outside_the_character_set: bool,
) -> Option<TagTextRefusal> {
    if failed.is_empty() {
        return None;
    }
    let clauses: Vec<String> = failed
        .iter()
        .map(|text| tag_text_clause(member, *text))
        .collect();
    Some(TagTextRefusal {
        modeled: ValidationException {
            message: envelope(&clauses),
            reason: crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
            field_list: Some(
                failed
                    .iter()
                    .map(|text| ValidationExceptionField {
                        name: member.to_string(),
                        message: bundled_requirement(*text),
                    })
                    .collect(),
            ),
        },
        outside_the_character_set,
    })
}

/// One bundled report as a clause of the envelope: it names the collection MEMBER,
/// never the entry or element that carried the text.
fn tag_text_clause(member: &str, text: TagText) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: {}",
        bundled_requirement(text)
    )
}

/// `1 validation error detected: <clause>` / `N validation errors detected:
/// <clause>; <clause>`, each clause as [`clause_for`] words it.
///
/// Two violations that read as the SAME clause are one report: a bundled report names
/// the collection member rather than the entry, so a map with two offending entries
/// states its rule once.
fn validation_envelope(violations: &[Violation]) -> String {
    let mut clauses: Vec<String> = Vec::new();
    for clause in violations.iter().map(clause_for) {
        if !clauses.contains(&clause) {
            clauses.push(clause);
        }
    }
    envelope(&clauses)
}

/// The counted envelope `clauses` are stated in.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        // The framework only calls this with at least one violation; an empty
        // set still has to read as a refusal rather than as an empty sentence.
        0 => "1 validation error detected".to_string(),
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// One violation as DSQL states it: the member and the requirement it failed,
/// with no echo of the value the caller sent.
fn clause_for(violation: &Violation) -> String {
    if let Some((member, text)) = tag_text_violation(violation) {
        return tag_text_clause(member, text);
    }
    let path = &violation.path;
    // `ViolationKind` is `#[non_exhaustive]`: a class this service has no wording
    // for keeps the framework's own clause rather than being dropped.
    let Some(requirement) = requirement_for(&violation.kind) else {
        return violation.message();
    };
    if matches!(violation.kind, ViolationKind::MissingRequiredMember) {
        // An absent member has no value to withhold, so the clause names the
        // absence itself.
        return format!("Value null at '{path}' failed to satisfy constraint: {requirement}");
    }
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement a violation of `kind` failed, as DSQL words it — the half of a
/// clause that says what the member had to satisfy, and the sentence a `fieldList`
/// entry carries for that member. `None` for a constraint class this service has no
/// wording for.
fn requirement_for(kind: &ViolationKind) -> Option<String> {
    Some(match kind {
        ViolationKind::MissingRequiredMember => "Member must not be null".to_string(),
        ViolationKind::MinLength(min) => {
            format!("Member must have length greater than or equal to {min}")
        }
        ViolationKind::MaxLength(max) => {
            format!("Member must have length less than or equal to {max}")
        }
        ViolationKind::MinValue(min) => {
            format!("Member must have value greater than or equal to {min}")
        }
        ViolationKind::MaxValue(max) => {
            format!("Member must have value less than or equal to {max}")
        }
        ViolationKind::Pattern(pattern) => format!(
            "Member must satisfy regular expression pattern: {}",
            unanchored(pattern)
        ),
        ViolationKind::EnumValue(allowed) => {
            format!("Member must satisfy enum value set: [{}]", allowed.join(", "))
        }
        ViolationKind::UniqueItems => "Member must have unique values".to_string(),
        _ => return None,
    })
}

/// A `@pattern` as DSQL quotes it: the modelled regex without its leading `^`
/// and trailing `$`, which are the anchors Smithy's find-semantics make
/// redundant and which AWS does not print.
fn unanchored(pattern: &str) -> &str {
    let without_caret = pattern.strip_prefix('^').unwrap_or(pattern);
    without_caret.strip_suffix('$').unwrap_or(without_caret)
}

/// The response this service answers a request it refuses before `O`'s handler runs,
/// or `None` when the request reaches that handler.
///
/// Two refusals are stated here, each in the body its own error class owes: the
/// modelled `ValidationException` for a member that did not validate, and — on the
/// ARN-addressed tagging surface alone ([`is_tagging_frontend`]) — that frontend's own
/// [`BAD_REQUEST_CODE`] with [`TAG_CHARACTER_SET_MESSAGE`] for caller-supplied tag text
/// carrying a character the tag character set excludes, which is not a modelled shape
/// and so carries the sentence alone.
///
/// `None` when the refusal is not either of those to state (a tag map over its modelled
/// maximum) or when the error cannot be serialized: both leave the framework's own
/// refusal path to answer, worded by `super`'s `override_refusal` from the same helpers,
/// rather than answering a 400 with nothing in it.
pub(super) fn modeled_refusal<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<RtResponse> {
    match refusal_for::<O>(protocol, req)? {
        PreDispatchRefusal::Modeled(refused) => protocol
            .serialize_error(
                &refused,
                &SCHEMA_VALIDATION_EXCEPTION,
                VALIDATION_EXCEPTION_CODE,
                VALIDATION_EXCEPTION_STATUS,
            )
            .ok(),
        PreDispatchRefusal::OutsideTheTagCharacterSet => protocol
            .serialize_error(
                &crate::scaffolded::BadRequestException::new(TAG_CHARACTER_SET_MESSAGE),
                &crate::scaffolded::BAD_REQUEST_EXCEPTION_SCHEMA,
                BAD_REQUEST_CODE,
                crate::state::BAD_REQUEST_STATUS,
            )
            .ok(),
    }
}

/// What refuses a request before its handler runs: the modelled `ValidationException`,
/// or the tagging frontend's own refusal of tag text outside the tag character set,
/// which no shape of this model declares.
enum PreDispatchRefusal {
    /// See [`fields_that_did_not_validate`].
    Modeled(ValidationException),
    /// See [`TAG_CHARACTER_SET_MESSAGE`].
    OutsideTheTagCharacterSet,
}

/// What refuses `req` before `O`'s handler runs, or `None` when nothing does.
///
/// The three classes, in the order a request meets them:
///
/// * a value the member's modelled TYPE could not be read from — the type refused it,
///   so there is no constraint to name and the reason is [`REASON_CANNOT_PARSE`];
/// * a `@required` member absent, found while READING the request;
/// * a value that was read and then fell outside a declared constraint.
///
/// The last two are the same refusal to a caller — a field that did not validate — so
/// they are stated the same way, with [`crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED`]
/// and a `fieldList` naming each member. Every class comes from the framework's own
/// machinery (the protocol's deserializer and `constraints::validate` over the built
/// input) over the same input schema, so this cannot find a different refusal from the
/// walk that runs behind it. A body the codec cannot OPEN at all is not a refusal of a
/// value and is left to the framework's own rendering.
///
/// The one class this decides by OPERATION is tag text outside the tag character set:
/// the tagging frontend words it itself, so on one of its operations that class is
/// answered here rather than as a member-level constraint report.
fn refusal_for<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<PreDispatchRefusal> {
    let mut deserializer = protocol.deserialize_input(req, O::INPUT_SCHEMA).ok()?;
    let read = <O::Input as DeserializableStruct>::deserialize(&mut *deserializer);
    drop(deserializer);
    match read {
        Ok(input) => {
            let violations = constraints::validate(&input, O::INPUT_SCHEMA);
            if is_tagging_frontend(O::NAME)
                && violations.iter().any(is_outside_the_tag_character_set)
            {
                return Some(PreDispatchRefusal::OutsideTheTagCharacterSet);
            }
            fields_that_did_not_validate(&violations).map(PreDispatchRefusal::Modeled)
        }
        Err(SerdeError::MissingMember { member_name }) => fields_that_did_not_validate(&[
            Violation {
                path: member_name,
                kind: ViolationKind::MissingRequiredMember,
                value: None,
                sensitive: false,
            },
        ])
        .map(PreDispatchRefusal::Modeled),
        // The body was open and read as this protocol, but a value would not go into
        // the member it is bound to. A catch-all because `SerdeError` is
        // `#[non_exhaustive]`: a codec failure this service does not name must still
        // carry a reason rather than fall through to a body without one.
        Err(unreadable) => Some(PreDispatchRefusal::Modeled(ValidationException {
            message: unreadable.to_string(),
            reason: REASON_CANNOT_PARSE.to_string(),
            field_list: None,
        })),
    }
}

/// `violations` as the modelled `ValidationException` for fields that did not
/// validate, or `None` when there is none to state — an empty set, and the tag map
/// overflow [`refused_for`] answers as a bad request body instead.
///
/// Reachable from the rest of the crate because a MODELLED constraint this walk
/// cannot reach — `@uniqueItems` over a list whose elements are structures, which
/// the walk records no rendering for — is refused by the handler that owns the
/// member, and that refusal has to read exactly as this one does.
pub(crate) fn fields_that_did_not_validate(
    violations: &[Violation],
) -> Option<ValidationException> {
    if violations.is_empty() || violations.iter().any(is_tag_map_overflow) {
        return None;
    }
    Some(ValidationException {
        message: validation_envelope(violations),
        reason: crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: field_list(violations),
    })
}

/// One `fieldList` entry per violated member: the member's path from the request
/// root, and the requirement it failed — the collection member and its bundled
/// requirement where the text inside a collection failed, matching the clause the
/// envelope states. `None` when no violation names a member, so the optional list is
/// absent rather than empty.
fn field_list(violations: &[Violation]) -> Option<Vec<ValidationExceptionField>> {
    let mut fields: Vec<ValidationExceptionField> = Vec::new();
    for violation in violations {
        let (name, message) = match tag_text_violation(violation) {
            Some((member, text)) => (member.to_string(), bundled_requirement(text)),
            None if violation.path.is_empty() => continue,
            None => (
                violation.path.clone(),
                // `name` and `message` are both `@required` on the field shape, so a
                // class this service has no wording for still carries the framework's
                // own clause rather than an empty sentence.
                requirement_for(&violation.kind).unwrap_or_else(|| violation.message()),
            ),
        };
        if !fields
            .iter()
            .any(|field| field.name == name && field.message == message)
        {
            fields.push(ValidationExceptionField { name, message });
        }
    }
    (!fields.is_empty()).then_some(fields)
}

#[cfg(test)]
mod tests {
    //! The wording of a refusal and the members it fills. What reaches the wire, for
    //! which request, is pinned over the router in
    //! `tests/all/boundary_validation_exception.rs`.

    use super::*;

    /// A violation of `kind` on `path`.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: None,
            sensitive: false,
        }
    }

    /// Every constraint class fills `reason` and names its member in `fieldList`,
    /// with the requirement as the clause states it.
    #[test]
    fn every_constraint_class_names_its_member_and_a_reason() {
        let classes = [
            ViolationKind::MissingRequiredMember,
            ViolationKind::MinLength(1),
            ViolationKind::MaxLength(200),
            ViolationKind::MinValue("1".to_string()),
            ViolationKind::MaxValue("100".to_string()),
            ViolationKind::Pattern("^[a-z0-9]{26}$".to_string()),
            ViolationKind::EnumValue(vec!["JSON".to_string()]),
            ViolationKind::UniqueItems,
        ];
        for kind in classes {
            let refused = fields_that_did_not_validate(&[violation("identifier", kind.clone())])
                .unwrap_or_else(|| panic!("case {kind:?}: must be refused"));
            assert_eq!(
                refused.reason,
                crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED,
                "case {kind:?}: expected the field-validation reason, got {:?}",
                refused.reason
            );
            let fields = refused.field_list.unwrap_or_default();
            assert_eq!(
                fields.len(),
                1,
                "case {kind:?}: expected one field, got {fields:?}"
            );
            assert_eq!(
                fields[0].name, "identifier",
                "case {kind:?}: expected the member's name, got {:?}",
                fields[0].name
            );
            assert!(
                !fields[0].message.is_empty(),
                "case {kind:?}: the field message is @required, got {:?}",
                fields[0].message
            );
            assert!(
                refused.message.contains(&fields[0].message),
                "case {kind:?}: the envelope must state the same requirement as the \
                 field, got {:?} and {:?}",
                refused.message,
                fields[0].message
            );
        }
    }

    /// A tag map over its modelled maximum is not this shape's refusal to state.
    #[test]
    fn a_tag_map_overflow_is_left_to_the_bad_request_body() {
        let overflow = violation("tags", ViolationKind::MaxLength(TAG_MAP_MAX_ENTRIES));
        assert!(
            fields_that_did_not_validate(std::slice::from_ref(&overflow)).is_none(),
            "case a tag map over its maximum: must not be a ValidationException"
        );
        assert_eq!(
            refused_for(&[overflow]).code,
            BAD_REQUEST_CODE,
            "case a tag map over its maximum: must be the bad-request body code"
        );
    }

    /// Tag text that left a constraint its shape declares is the modelled
    /// `ValidationException`, stated as the bundled report for the collection it
    /// arrived in — wherever inside the two tag members the walk reports it, whichever
    /// constraint it left, and without the bundling reaching another member's pattern.
    #[test]
    fn tag_text_outside_its_constraints_is_the_bundled_constraint_report() {
        let pattern = ViolationKind::Pattern(crate::state::TAG_TEXT_PATTERN.to_string());
        let cases = [
            (
                "tags.bad!key",
                pattern.clone(),
                "tags",
                "Map value must satisfy constraint:",
            ),
            (
                "tags.",
                pattern.clone(),
                "tags",
                "Map value must satisfy constraint:",
            ),
            (
                "tags.a-very-long-value",
                ViolationKind::MaxLength(crate::state::TAG_VALUE_MAX_LENGTH as i64),
                "tags",
                "Map value must satisfy constraint:",
            ),
            (
                "tagKeys.1.member",
                pattern.clone(),
                "tagKeys",
                "Member must satisfy constraint:",
            ),
            (
                "tagKeys.1.member",
                ViolationKind::MaxLength(crate::state::TAG_KEY_MAX_LENGTH as i64),
                "tagKeys",
                "Member must satisfy constraint:",
            ),
        ];
        for (path, kind, member, frame) in cases {
            let outside = violation(path, kind);
            let refused = refused_for(std::slice::from_ref(&outside));
            assert_eq!(
                refused.code, VALIDATION_EXCEPTION_CODE,
                "case {path:?}: expected the modelled code, got {:?}",
                refused.code
            );
            let expected = format!(
                "1 validation error detected: Value at '{member}' failed to satisfy \
                 constraint: {frame} ["
            );
            assert!(
                refused.message.starts_with(&expected),
                "case {path:?}: expected a report starting {expected:?}, got {:?}",
                refused.message
            );
            let modeled = fields_that_did_not_validate(std::slice::from_ref(&outside))
                .unwrap_or_else(|| panic!("case {path:?}: must be a ValidationException"));
            assert_eq!(
                modeled.message, refused.message,
                "case {path:?}: both paths must word one refusal identically, got {:?}",
                modeled.message
            );
            let fields = modeled.field_list.unwrap_or_default();
            assert_eq!(
                fields
                    .iter()
                    .map(|field| field.name.as_str())
                    .collect::<Vec<_>>(),
                vec![member],
                "case {path:?}: fieldList must name the collection member, got {fields:?}"
            );
        }
        // The bundling does not reach another member's pattern.
        let elsewhere = violation("identifier", pattern);
        let refused = refused_for(std::slice::from_ref(&elsewhere));
        assert!(
            refused
                .message
                .ends_with("Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*"),
            "case a pattern on another member: must keep the plain clause, got {:?}",
            refused.message
        );
    }

    /// Caller-supplied tag TEXT carrying a character the tag character set excludes is
    /// the tagging frontend's own refusal — its code and the one fixed sentence for the
    /// class — on the surface the model binds to `/tags/{resourceArn}` and on that
    /// surface alone: an operation that takes tags in its own request BODY reports that
    /// same text as the member-level constraint failure it is, which is what each
    /// surface's recorded reply carries.
    #[test]
    fn only_the_tagging_frontend_words_text_outside_the_character_set_itself() {
        // Which operations that surface serves, and which carry tags in their own body.
        for operation in ["TagResource", "UntagResource", "ListTagsForResource"] {
            assert!(
                is_tagging_frontend(operation),
                "case {operation:?}: the model binds it to /tags/{{resourceArn}}"
            );
        }
        for operation in ["CreateCluster", "CreateStream", "UpdateCluster"] {
            assert!(
                !is_tagging_frontend(operation),
                "case {operation:?}: it is not bound to /tags/{{resourceArn}}"
            );
        }

        // The handler's two wordings of one refusal, for the text of either collection
        // and either half of an entry. The character set decides on the tagging surface
        // even where a length bound was left as well, because the sentence for that
        // class says nothing about a member.
        let halves = [
            ("a map's keys", TAG_MAP_MEMBER, TagText::MapKey),
            ("a map's values", TAG_MAP_MEMBER, TagText::MapValue),
            (
                "a key list's elements",
                crate::state::TAG_KEYS_MEMBER,
                TagText::ListElement,
            ),
        ];
        for (case, member, half) in halves {
            let outside_the_set = || {
                tags_outside_their_constraints(member, &[half], true)
                    .unwrap_or_else(|| panic!("case {case:?}: must be a refusal"))
            };
            match outside_the_set().into_tagging_frontend_error(|invalid| invalid) {
                crate::scaffolded::Scaffolded::BadRequestException(refused) => assert_eq!(
                    refused.message, TAG_CHARACTER_SET_MESSAGE,
                    "case {case:?}: expected {TAG_CHARACTER_SET_MESSAGE:?}, got {:?}",
                    refused.message
                ),
                other => panic!(
                    "case {case:?}: the tagging surface answers the frontend's own \
                     refusal, got {other:?}"
                ),
            }
            match outside_the_set().into_modeled_error(|invalid| invalid) {
                crate::scaffolded::Scaffolded::Modeled(invalid) => assert_eq!(
                    invalid.message,
                    format!("1 validation error detected: {}", tag_text_clause(member, half)),
                    "case {case:?}: a create reports the bundled constraint report, got {:?}",
                    invalid.message
                ),
                other => panic!(
                    "case {case:?}: a create answers the modelled ValidationException, \
                     got {other:?}"
                ),
            }
        }

        // Text that merely left a length bound is the modelled report on BOTH surfaces.
        let too_long = tags_outside_their_constraints(TAG_MAP_MEMBER, &[TagText::MapKey], false)
            .expect("a key outside its length bounds is a refusal");
        match too_long.into_tagging_frontend_error(|invalid| invalid) {
            crate::scaffolded::Scaffolded::Modeled(invalid) => assert!(
                invalid.message.contains("failed to satisfy constraint"),
                "case a key past its maximum: expected the bundled report, got {:?}",
                invalid.message
            ),
            other => panic!(
                "case a key past its maximum: the length class stays modelled, got {other:?}"
            ),
        }

        // And the walk's own path reports that class against the member, whichever
        // operation the request named, because a `Refusal` names no operation: the
        // tagging surface's own wording is stated by `refusal_for`, which knows it.
        let outside = violation(
            "tags.bad!key",
            ViolationKind::Pattern(crate::state::TAG_TEXT_PATTERN.to_string()),
        );
        assert_eq!(
            refused_for(std::slice::from_ref(&outside)).code,
            VALIDATION_EXCEPTION_CODE,
            "case the framework's own refusal path: expected the modelled code"
        );
    }

    /// A tag KEY the walk never reaches is refused in the very same words, with the
    /// key's own declared bounds, and two offending entries of one map are one report.
    #[test]
    fn a_tag_key_is_refused_with_the_report_for_its_own_shape() {
        let refused = length_report(TAG_MAP_MEMBER, &[TagText::MapKey]);
        assert_eq!(
            refused.message,
            "1 validation error detected: Value at 'tags' failed to satisfy constraint: \
             Map keys must satisfy constraint: [Member must have length less than or equal \
             to 128, Member must have length greater than or equal to 1, Member must satisfy \
             regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*]",
            "expected the bundled report for TagKey, got {:?}",
            refused.message
        );
        assert_eq!(
            refused.reason,
            crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED,
            "expected the field-validation reason, got {:?}",
            refused.reason
        );

        let both = length_report(TAG_MAP_MEMBER, &[TagText::MapKey, TagText::MapValue]);
        assert!(
            both.message.starts_with("2 validation errors detected: "),
            "expected both halves counted, got {:?}",
            both.message
        );

        let too_long = ViolationKind::MaxLength(crate::state::TAG_VALUE_MAX_LENGTH as i64);
        let twice = [
            violation("tags.one", too_long.clone()),
            violation("tags.two", too_long),
        ];
        let refused = fields_that_did_not_validate(&twice).expect("two entries are a refusal");
        assert!(
            refused.message.starts_with("1 validation error detected: "),
            "two offending entries of one map are one report, got {:?}",
            refused.message
        );
        assert_eq!(
            refused.field_list.unwrap_or_default().len(),
            1,
            "two offending entries of one map name the member once"
        );

        assert!(
            tags_outside_their_constraints(TAG_MAP_MEMBER, &[], false).is_none(),
            "tag text inside its constraints is not a refusal"
        );
    }

    /// The modelled `ValidationException` a refusal of `failed` on `member` states
    /// where the text left a declared length bound, which every surface of this service
    /// reports the same way.
    fn length_report(member: &str, failed: &[TagText]) -> ValidationException {
        let refusal = tags_outside_their_constraints(member, failed, false)
            .unwrap_or_else(|| panic!("case {member:?} {failed:?}: expected a refusal"));
        match refusal.into_modeled_error(|invalid| invalid) {
            crate::scaffolded::Scaffolded::Modeled(invalid) => invalid,
            other => panic!("case {member:?} {failed:?}: expected a length report, got {other:?}"),
        }
    }

    /// Several violations are counted in one envelope and each names its member.
    #[test]
    fn several_violations_are_stated_together() {
        let refused = fields_that_did_not_validate(&[
            violation("identifier", ViolationKind::Pattern("^[a-z0-9]{26}$".to_string())),
            violation("maxResults", ViolationKind::MinValue("1".to_string())),
        ])
        .expect("two violations are a refusal");
        assert!(
            refused.message.starts_with("2 validation errors detected: "),
            "expected the counted envelope, got {:?}",
            refused.message
        );
        let names: Vec<String> = refused
            .field_list
            .unwrap_or_default()
            .into_iter()
            .map(|field| field.name)
            .collect();
        assert_eq!(
            names,
            vec!["identifier".to_string(), "maxResults".to_string()],
            "every violated member must be named, got {names:?}"
        );
    }

    /// A `@pattern` is quoted as modelled minus its anchors, in the clause and in
    /// the field entry alike.
    #[test]
    fn a_pattern_is_quoted_unanchored() {
        let refused = fields_that_did_not_validate(&[violation(
            "identifier",
            ViolationKind::Pattern("^[a-z0-9]{26}$".to_string()),
        )])
        .expect("a pattern violation is a refusal");
        assert!(
            !refused.message.contains('^') && !refused.message.contains('$'),
            "expected the pattern unanchored, got {:?}",
            refused.message
        );
        let fields = refused.field_list.unwrap_or_default();
        assert!(
            fields[0].message.ends_with("[a-z0-9]{26}"),
            "expected the field to quote the pattern unanchored, got {:?}",
            fields[0].message
        );
    }
}
