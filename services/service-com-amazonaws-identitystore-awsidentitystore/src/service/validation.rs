// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a request the boundary validator refused.
//!
//! The validator checks a request against the model's own constraints BEFORE any handler
//! runs and hands the service the violations it found, each as a member path, the
//! constraint class it failed and the value it held. [`message`] turns those into the
//! `ValidationException` message this service states; it is reached from
//! [`crate::service`]'s `override_refusal`, the one seam that sees a pre-handler refusal.
//!
//! Six rules distinguish it from the framework's default wording, and each holds for
//! every member of every operation, not for the ones a report happened to cite:
//!
//! 1. a reported `@pattern` is the expression the check that REFUSED the value applied,
//!    with the `^`/`$` anchors dropped (Smithy pattern semantics are a find, so an anchor is
//!    not part of what was applied): the framework's own clause states the class the
//!    framework holds the value to, and a clause from one of this service's checks states
//!    that check's own expression ([`runtime_pattern`]);
//! 2. the offending value is NOT echoed for a member the model marks `@sensitive`
//!    ([`SENSITIVE_MEMBERS`]) — the member path and the constraint still are;
//! 3. violations on the scalar ELEMENTS of a list member are reported once, at the list
//!    member, with the full set of constraints its element shape declares
//!    ([`element_constraint_clauses`]) — at that member's own path, however deeply inside
//!    the input the member sits;
//! 4. a value longer than the maximum of the ATTRIBUTE TEXT shape its member targets is
//!    stated as the attribute's size rather than as a constraint clause
//!    ([`attribute_size_statement`]): that one class of refusal is a sentence about the
//!    attribute, and it names the attribute by its path with no list position in it;
//! 5. a member that failed several of its OWN constraints reports every one of them, in
//!    the order this API states the classes in — the `@length` bound first for a member
//!    whose `@pattern` is a character CLASS, which is what constrains free text, and the
//!    `@pattern` first for a member whose expression is a structural grammar
//!    ([`in_reported_order`]);
//! 6. the constraint set the elements of a collection — or the KEYS of a map — must
//!    satisfy is one clause stating the whole set, over the member's value as the caller
//!    sent it ([`constrained_part_message`], for the parts of a request the boundary walk
//!    does not visit).
//!
//! NOTE on where this belongs: the rules are AWS's wording, not this service's,
//! and sibling services carry their own copies of parts of them (an `unanchored` helper,
//! the same composite list-member clause, the envelope itself — `grep -rln 'fn
//! unanchored' services/*/src`). `services/common/src/validation.rs` is the staged home
//! for exactly the three clause rules this module applies, and the envelope's
//! counting/joining is already rendered by the framework
//! (`aws_smithy_schema_server::constraints::envelope`, which cannot be reused here
//! because it words each clause through `Violation::message` with no hook for the
//! redaction and list folding above); `bound` likewise re-derives the framework's private
//! `render_bound`. As that staged module's own header asks, this is the note rather than
//! a silent fourth copy: migrating them is one change of its own — it re-words services
//! whose recorded behaviour their own suites pin, and the framework half is in the
//! read-only vendored tree — so it is not made here under one service's issue. All this
//! module holds that is service-specific is [`SENSITIVE_MEMBERS`] and
//! [`ATTRIBUTE_TEXT_MEMBERS`], which is what such a move would need from a service.

use std::collections::HashMap;

use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::constraints::{
    path, ElementConstraintsTrait, EnumTrait, LengthTrait, PatternTrait, RangeTrait, Violation,
    ViolationKind,
};

use super::refused_request;

/// The path segment the validating walk writes for the step from a collection into one
/// of its elements: a list element's path is `<member>.<1-based index>.member`.
///
/// `pub(crate)` because a check this service applies itself names the member it is about in
/// the same spelling ([`crate::service::refused_request`] builds those paths).
pub(crate) const COLLECTION_STEP: &str = "member";

/// The clause separator inside the AWS validation envelope.
const CONSTRAINT_SEPARATOR: &str = " failed to satisfy constraint: ";

/// The opening of the requirement that reports a `@pattern`; the rest of that clause is
/// the expression itself.
const PATTERN_REQUIREMENT: &str = "Member must satisfy regular expression pattern: ";

/// The ARN partition as the model's patterns spell it: a wildcard that admits any string
/// of lower-case letters and hyphens after `aws`.
const MODEL_PARTITION_WILDCARD: &str = "aws[a-z-]*";

/// The ARN partition as this API states it: the partition GRAMMAR — `aws` followed by up
/// to three `-<segment>` parts, which is every published partition name (`aws`, `aws-cn`,
/// `aws-us-gov`, `aws-iso`, `aws-iso-b`, …) and nothing else.
const RUNTIME_PARTITION_FORM: &str = "aws(-[a-z]{1,5}){0,3}";

/// The character class this model's two sensitive TEXT shapes spell: letters, marks,
/// symbols, numbers, punctuation, tab, newline, carriage return and the three space
/// characters the model writes literally (U+0020, U+00A0, U+3000).
const MODEL_TEXT_CLASS: &str = "[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\t\\n\\r \u{a0}\u{3000}]";

/// The class this API APPLIES to those shapes: the same characters and the Unicode FORMAT
/// category, which is the class its own refusal of such a member names
/// ([`crate::state::applied_constraints`] applies it). A value outside THIS class is refused
/// at the request boundary, and its clause states it; a value it admits is text this API
/// stores, except at the one member a listing SEARCHES records by — a filter's value — where
/// the narrower class the shape declares is applied a second time and stated as that check
/// wrote it ([`PatternSource::Applied`]).
const RUNTIME_TEXT_CLASS: &str = "[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\p{Cf}\\t\\n\\r \u{a0}\u{3000}]";

/// The member names this service's model marks `@sensitive`.
///
/// `@sensitive` is a MODEL fact that the generated runtime `Schema` does not carry —
/// codegen captures the constraint traits (`@length`, `@range`, `@pattern`, `@enum`,
/// `@uniqueItems`) and nothing else — so the set is restated here from the model: every
/// member whose target is one of its five sensitive string shapes, `UserName`,
/// `GroupDisplayName`, `SensitiveStringType`, `ExternalIdIssuer` and
/// `ExternalIdIdentifier`
/// (`smithy_query(query="closure",operation="CreateUser")` plus
/// `smithy_query(query="shape",shape="CreateGroupRequest,Filter,ExternalId")`).
///
/// By member NAME, because in this model a name that targets a sensitive shape does so
/// everywhere it appears: the only name shared with a non-sensitive member is
/// `attributeValue` (sensitive on `Filter`, an unconstrained `document` on
/// `UniqueAttribute` and `AttributeOperation`, whose only possible violation is an
/// absent required member — which echoes no value either way).
///
/// A hand-maintained restatement of a model fact drifts when the model changes, so it is
/// not left to review: `tests/all/error_message_rules.rs` derives the same set from the
/// model's own `@sensitive` traits and fails when the two disagree, which is why this is
/// `pub`.
pub const SENSITIVE_MEMBERS: &[&str] = &[
    "attributeValue",
    "birthdate",
    "country",
    "description",
    "display",
    "displayName",
    "familyName",
    "formatted",
    "givenName",
    "honorificPrefix",
    "honorificSuffix",
    "id",
    "issuer",
    "locale",
    "locality",
    "middleName",
    "nickName",
    "postalCode",
    "preferredLanguage",
    "profileUrl",
    "region",
    "streetAddress",
    "timezone",
    "title",
    "type",
    "userName",
    "userType",
    "value",
    "website",
];

/// The member names this service's model gives one of its ATTRIBUTE TEXT shapes —
/// `SensitiveStringType` and `GroupDisplayName`, the two interchangeable sensitive text
/// shapes every user and group attribute that holds free text targets
/// (`@length(1..1024)` and one shared `@pattern`).
///
/// A MAX-length violation of one of these is the one refusal this service states as a
/// sentence about the attribute rather than as a constraint clause
/// ([`attribute_size_statement`]), so the set has to be known by member name: the
/// violation a refusal is worded from carries a member PATH and a constraint class, and
/// the shape the member targets is a MODEL fact the runtime `Schema` of a nested member
/// does not carry (codegen attaches a member's own constraint traits and nothing that
/// names its target shape).
///
/// Restated from the model, like [`SENSITIVE_MEMBERS`] beside it and audited the same
/// way: `tests/all/error_message_rules.rs` derives the same set from the model's own
/// member targets and fails when the two disagree, which is why this is `pub`. The names
/// are every member whose target is one of those two shapes
/// (`smithy_query(query="closure",operation="CreateUser,UpdateGroup")` plus
/// `smithy_query(query="shape",shape="Group,Filter")`); by NAME, because in this model
/// each of these names targets that shape wherever it appears — `attributeValue`
/// included, which is this text on `Filter` and an unconstrained `document` elsewhere,
/// and a document declares no length to exceed.
pub const ATTRIBUTE_TEXT_MEMBERS: &[&str] = &[
    "attributeValue",
    "birthdate",
    "country",
    "description",
    "display",
    "displayName",
    "familyName",
    "formatted",
    "givenName",
    "honorificPrefix",
    "honorificSuffix",
    "locale",
    "locality",
    "middleName",
    "nickName",
    "postalCode",
    "preferredLanguage",
    "profileUrl",
    "region",
    "streetAddress",
    "timezone",
    "title",
    "type",
    "userType",
    "value",
    "website",
];

/// Every operation input shape of this service, as the schemas codegen derives from the
/// Smithy model — the only runtime source for what a member declares. One entry per
/// operation file in `src/ops/`.
///
/// A hand-maintained restatement of a model fact drifts, and silently: an operation left
/// out of it loses rule 3 for its list members. So it is not left to review either —
/// `tests/all/error_message_rules.rs` counts the operations the model declares and fails
/// when this does not cover them all, which is why it is `pub`.
pub fn input_schemas() -> [&'static Schema; 22] {
    use crate::ops::types;

    [
        types::CREATE_GROUP_INPUT_SCHEMA,
        types::CREATE_GROUP_MEMBERSHIP_INPUT_SCHEMA,
        types::CREATE_USER_INPUT_SCHEMA,
        types::DELETE_GROUP_INPUT_SCHEMA,
        types::DELETE_GROUP_MEMBERSHIP_INPUT_SCHEMA,
        types::DELETE_USER_INPUT_SCHEMA,
        types::DESCRIBE_GROUP_INPUT_SCHEMA,
        types::DESCRIBE_GROUP_MEMBERSHIP_INPUT_SCHEMA,
        types::DESCRIBE_IDENTITY_STORE_INPUT_SCHEMA,
        types::DESCRIBE_USER_INPUT_SCHEMA,
        types::GET_GROUP_ID_INPUT_SCHEMA,
        types::GET_GROUP_MEMBERSHIP_ID_INPUT_SCHEMA,
        types::GET_USER_ID_INPUT_SCHEMA,
        types::IS_MEMBER_IN_GROUPS_INPUT_SCHEMA,
        types::LIST_GROUPS_INPUT_SCHEMA,
        types::LIST_GROUP_MEMBERSHIPS_FOR_MEMBER_INPUT_SCHEMA,
        types::LIST_GROUP_MEMBERSHIPS_INPUT_SCHEMA,
        types::LIST_IDENTITY_STORES_INPUT_SCHEMA,
        types::LIST_USERS_INPUT_SCHEMA,
        types::UPDATE_GROUP_INPUT_SCHEMA,
        types::UPDATE_IDENTITY_STORE_INPUT_SCHEMA,
        types::UPDATE_USER_INPUT_SCHEMA,
    ]
}

/// Every structure an operation input carries as a MEMBER that declares constrained
/// collection members of its own.
///
/// An input schema's member carries that member's own traits and not the members of the
/// shape it targets, so a list nested inside a structure is reachable only through that
/// structure's own schema. `NetworkConfiguration` is the one such shape of this model: the
/// only structure member of an operation input that holds lists at all
/// (`smithy_query(query="shape",shape="NetworkConfiguration")`, whose three lists each
/// constrain their elements).
///
/// A hand-maintained restatement of a model fact drifts, and silently: a shape left out of
/// it loses rule 3 for its list members. So it is not left to review either —
/// `tests/all/error_message_rules.rs` derives every list member the model constrains the
/// elements of and fails when [`element_constraint_clauses`] resolves none for one.
fn nested_schemas() -> [&'static Schema; 1] {
    use crate::ops::types;

    [types::NETWORK_CONFIGURATION_SCHEMA]
}

/// Every schema the element constraint set of a list member can be read off: the operation
/// inputs and the structures they carry ([`input_schemas`], [`nested_schemas`]).
fn constrained_schemas() -> impl Iterator<Item = &'static Schema> {
    input_schemas().into_iter().chain(nested_schemas())
}

/// One clause of the validation envelope, before it is worded.
#[derive(Debug)]
enum Clause {
    /// One violation, reported where the walk found it.
    Single(Violation),
    /// Every violation found on the scalar elements of ONE list member, reported at
    /// that member: `constraints` is the set its element shape declares and `values`
    /// the offending elements, in the order the walk met them. `withheld` is the
    /// framework's own reading of whether the member's values may be shown at all.
    ListMember {
        member: String,
        constraints: Vec<String>,
        values: Vec<String>,
        withheld: bool,
    },
}

/// Whose expression a clause reports when a value failed a `@pattern`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternSource {
    /// The MODEL's trait, as the framework's walk recorded it, restated as the expression
    /// this API holds the value to: the ARN partition as the partition grammar, and the
    /// sensitive text class with the Unicode format category ([`runtime_pattern`]).
    ModelTrait,
    /// The expression this service APPLIED itself, reported as written — the checks in
    /// [`crate::state::applied_constraints`] carry the expression they applied, so there is
    /// nothing to restate.
    Applied,
}

/// This service's `ValidationException` message for the violations the boundary
/// validator found, or `None` when it found none.
///
/// A value past the maximum of the attribute text shape its member targets is stated as
/// the attribute's own size ([`attribute_size_statement`]); every other violation is
/// worded in AWS's validation envelope: `1 validation error detected: <clause>`, or
/// `N validation errors detected: <clause>; <clause>` — where N counts the CLAUSES,
/// so a list member whose elements all failed is one error, not one per element.
pub fn message(violations: &[Violation]) -> Option<String> {
    worded(violations, PatternSource::ModelTrait)
}

/// The same message for the violations one of this service's OWN checks found
/// ([`crate::state::applied_constraints`]): each reports the expression that check
/// applied, as written.
pub fn applied_message(violations: &[Violation]) -> Option<String> {
    worded(violations, PatternSource::Applied)
}

/// The message `violations` are worded in, reporting a `@pattern` from `source`.
fn worded(violations: &[Violation], source: PatternSource) -> Option<String> {
    if let Some(statement) = violations.iter().find_map(attribute_size_statement) {
        return Some(statement);
    }
    let ordered = in_reported_order(violations);
    let clauses: Vec<String> = group_violations(&ordered)
        .iter()
        .map(|clause| render_clause(clause, source))
        .collect();
    envelope(&clauses)
}

/// The envelope AWS states `clauses` in, or `None` when there are none.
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

/// The fixed text of the statement an over-long attribute value is refused with, around
/// the attribute's path and the maximum its shape declares.
const ATTRIBUTE_SIZE_STATEMENT: (&str, &str, &str) = (
    ": The attribute value of ",
    " is larger than max size ",
    ".",
);

/// The whole message a value past its ATTRIBUTE TEXT shape's maximum is refused with, or
/// `None` when this violation is not that.
///
/// `<path>: The attribute value of <path> is larger than max size <max>.` — a sentence
/// about the attribute, so it carries no clause and no envelope, and the path it names is
/// the ATTRIBUTE's ([`attribute_path`]): a member of a list element names the member, not
/// the position the element happened to hold.
///
/// Only a MAXIMUM, and only for these members: the minimum and the pattern of the very
/// same members are stated as constraint clauses, so the two forms are not
/// interchangeable.
fn attribute_size_statement(violation: &Violation) -> Option<String> {
    let ViolationKind::MaxLength(max) = &violation.kind else {
        return None;
    };
    let path = attribute_path(&violation.path);
    if !ATTRIBUTE_TEXT_MEMBERS.contains(&member_of(&violation.path)) {
        return None;
    }
    let (of, larger, stop) = ATTRIBUTE_SIZE_STATEMENT;
    Some(format!("{path}{of}{path}{larger}{max}{stop}"))
}

/// The ATTRIBUTE a member path names: the path with every list position — and the
/// collection step beside it — left out, because what the attribute-size statement names
/// is the attribute itself and a list carries one attribute however many entries it
/// holds.
fn attribute_path(path: &str) -> String {
    let segments: Vec<&str> = path
        .split('.')
        .filter(|segment| *segment != COLLECTION_STEP && segment.parse::<usize>().is_err())
        .collect();
    segments.join(".")
}

/// The member a path is about: the last segment that is neither the collection step nor
/// a list index, so an element of a list member counts as that member and a value inside
/// a struct element counts as its own member.
fn member_of(path: &str) -> &str {
    path.rsplit('.')
        .find(|segment| *segment != COLLECTION_STEP && segment.parse::<usize>().is_err())
        .unwrap_or(path)
}

/// The violations in the order this service reports them: the members in the order the
/// walk met them, and within one member its constraint classes in the order this API
/// states them.
///
/// A value can fail several constraints of ONE member: an empty string below its minimum
/// that its pattern admits no more, a resource id past its maximum that is also outside
/// its pattern. Every one of them is reported — and WHICH comes first follows what the
/// member's `@pattern` constrains. A pattern that is a character CLASS constrains which
/// characters free TEXT may hold, and such a member states the `@length` bound it broke
/// before the class; a pattern that is a structural grammar — an ARN, an identifier, a
/// dotted attribute path — states the grammar first ([`is_character_class`]). Neither is
/// the order the walk runs its checks in (length before pattern, whichever member), so the
/// order is restated here, and it is read off the EXPRESSION rather than off a list of
/// member names, so it holds for every member of every operation.
fn in_reported_order(violations: &[Violation]) -> Vec<Violation> {
    /// Where a constraint class sits in the order a member's clauses are stated in. Every
    /// other class keeps the walk's own order, after these two.
    fn rank(kind: &ViolationKind, character_class: bool) -> usize {
        match kind {
            ViolationKind::Pattern(_) if character_class => 1,
            ViolationKind::Pattern(_) => 0,
            ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) if character_class => 0,
            ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) => 1,
            _ => 2,
        }
    }

    // Where each member was first met, so the members keep the walk's order and one
    // member's own clauses are gathered at it — read once per violation rather than by
    // rescanning the slice per member, because the violation count is request-chosen and
    // the work may not be its square. What each member's pattern constrains is read the
    // same way, from the one violation that carries the expression: a member states its
    // classes in one order, so that reading is per member and not per clause.
    let mut first_seen: HashMap<&str, usize> = HashMap::new();
    let mut constrained_characters: HashMap<&str, bool> = HashMap::new();
    for violation in violations {
        let next = first_seen.len();
        first_seen.entry(violation.path.as_str()).or_insert(next);
        if let ViolationKind::Pattern(pattern) = &violation.kind {
            constrained_characters.insert(violation.path.as_str(), is_character_class(pattern));
        }
    }
    let mut ordered: Vec<(usize, usize, usize)> = violations
        .iter()
        .enumerate()
        .map(|(order, violation)| {
            let member = *first_seen
                .get(violation.path.as_str())
                .expect("every path was just indexed");
            let character_class = constrained_characters
                .get(violation.path.as_str())
                .copied()
                .unwrap_or(false);
            (member, rank(&violation.kind, character_class), order)
        })
        .collect();
    ordered.sort_unstable();
    ordered
        .into_iter()
        .map(|(_, _, order)| violations[order].clone())
        .collect()
}

/// Whether `pattern` constrains WHICH CHARACTERS a value may hold rather than the FORM it
/// must take: one character class, quantified, and nothing else — `[\p{L}\p{N}]+`,
/// `[-a-zA-Z0-9]*`, `[a-f]{1,4}`.
///
/// A grammar — an ARN, a dotted path, an identifier with a fixed layout — is anything else,
/// an expression that merely STARTS with a class included, because what follows the class
/// is the form the value has to take.
///
/// The anchors come off first: they are not part of what was applied, so they are not part
/// of what the expression IS either.
fn is_character_class(pattern: &str) -> bool {
    let unanchored = unanchored(pattern);
    let Some(body) = unanchored.strip_prefix('[') else {
        return false;
    };
    let mut escaped = false;
    for (index, character) in body.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' => escaped = true,
            ']' => return is_quantifier(&body[index + character.len_utf8()..]),
            _ => {}
        }
    }
    false
}

/// Whether `suffix` states how many times what precedes it repeats, and nothing more: one
/// of the three repetition characters, a `{n}`/`{n,}`/`{n,m}` count, or nothing at all.
fn is_quantifier(suffix: &str) -> bool {
    match suffix {
        "" | "+" | "*" | "?" => true,
        _ => suffix
            .strip_prefix('{')
            .and_then(|count| count.strip_suffix('}'))
            .is_some_and(|count| {
                !count.is_empty()
                    && count
                        .chars()
                        .all(|character| character.is_ascii_digit() || character == ',')
            }),
    }
}

/// What a composite constraint requirement is stated OF.
///
/// The model constrains these two through the collection MEMBER rather than through a
/// shape the boundary walk visits as a value of its own, so a service that applies one
/// itself states it in one clause naming the whole set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstrainedPart {
    /// The ELEMENTS of a list member.
    Elements,
    /// The KEYS of a map member.
    MapKeys,
}

impl ConstrainedPart {
    /// How the requirement names what it is about.
    fn subject(self) -> &'static str {
        match self {
            Self::Elements => "Member",
            Self::MapKeys => "Map keys",
        }
    }
}

/// The whole `ValidationException` message for a collection member whose `part` failed
/// the constraint set `constraints`, over `value` — the member as the caller sent it.
///
/// For the constraints this service applies ITSELF, where the boundary walk cannot:
/// a map's keys, which no codec writes as a constrained value, and an element shape whose
/// applied expression is narrower than the model's trait. The clause states the whole
/// SET, in the order a service reports it (the length maximum, the length minimum, the
/// pattern, and — for elements — that an element must not be null), because the set is
/// what the member's elements or keys have to satisfy and not the one rule this value
/// happened to break.
pub fn constrained_part_message(
    member: &str,
    value: &str,
    part: ConstrainedPart,
    constraints: &[ViolationKind],
) -> String {
    let requirements: Vec<String> = constraints
        .iter()
        .cloned()
        // The set is the one the check that states it applied, so each expression in it is
        // reported as that check wrote it.
        .map(|kind| requirement_text(kind, PatternSource::Applied))
        .collect();
    let clauses = [format!(
        "Value '{value}' at '{member}'{CONSTRAINT_SEPARATOR}{} must satisfy constraint: [{}]",
        part.subject(),
        requirements.join(", ")
    )];
    envelope(&clauses).expect("one clause is one message")
}

/// Fold the violations into one clause each, except those on the scalar elements of a
/// list member, which fold into one clause for that member.
///
/// Linear in the violations: each one is placed with a single hashed lookup, never a
/// scan of the clauses already accumulated, so the cost is not the product of two
/// request-derived factors — and the element constraint set, the one step that reads the
/// static schemas, is resolved once per list member rather than once per violation. The
/// validating walk hands over at most `MAX_VIOLATIONS` (100) violations per request (it
/// stops accumulating there), so the whole rendering is bounded by that cap however
/// large the body was.
fn group_violations(violations: &[Violation]) -> Vec<Clause> {
    let mut clauses: Vec<Clause> = Vec::new();
    // Which clause each already-seen list member folded into.
    let mut folded: HashMap<String, usize> = HashMap::new();
    for violation in violations {
        let Some(member) = element_list_member(&violation.path) else {
            clauses.push(Clause::Single(violation.clone()));
            continue;
        };
        if let Some(&index) = folded.get(member) {
            if let Some(Clause::ListMember { values, .. }) = clauses.get_mut(index) {
                // An element failing several element constraints arrives as several
                // violations carrying the same value; the clause reports the ELEMENTS
                // that failed, so one is not listed twice.
                if let Some(value) = violation.value.clone() {
                    if !values.contains(&value) {
                        values.push(value);
                    }
                }
            }
            continue;
        }
        // First violation on this member: whether it aggregates at all depends on the
        // element constraint set the model declares, so that is resolved here, once — by
        // the member's own NAME, the last segment of its path, because that is how the
        // shape that declares it names it.
        let Some(constraints) = element_constraint_clauses(member_of(member)) else {
            clauses.push(Clause::Single(violation.clone()));
            continue;
        };
        folded.insert(member.to_string(), clauses.len());
        clauses.push(Clause::ListMember {
            member: member.to_string(),
            constraints,
            values: violation.value.clone().into_iter().collect(),
            withheld: violation.sensitive,
        });
    }
    clauses
}

/// The clause's wording, reporting a `@pattern` from `source`.
fn render_clause(clause: &Clause, source: PatternSource) -> String {
    match clause {
        Clause::Single(violation) => {
            // A clause about a COLLECTION member quotes the collection the caller sent,
            // which the walk renders as its size alone ([`crate::service::refused_request`]
            // reads it from the request); every other clause quotes the value the
            // violation itself carries.
            let quoted = refused_request::quoted_collection(&violation.path);
            let value = quoted.as_deref().or(violation.value.as_deref());
            format!(
                "{} at '{}'{CONSTRAINT_SEPARATOR}{}",
                value_fragment(&violation.path, value, violation.sensitive),
                violation.path,
                requirement_text(violation.kind.clone(), source)
            )
        }
        Clause::ListMember {
            member,
            constraints,
            values,
            withheld,
        } => {
            // The value a list member failed on is the collection AS SENT: a caller that
            // diffs the quoted value against its request finds it. The offending elements
            // are what is left when the request cannot be read — one element that failed
            // several of the element constraints is still one element.
            let shown = refused_request::quoted_collection(member)
                .or_else(|| (!values.is_empty()).then(|| format!("[{}]", values.join(", "))));
            format!(
                "{} at '{member}'{CONSTRAINT_SEPARATOR}Member must satisfy constraint: [{}]",
                value_fragment(member, shown.as_deref(), *withheld),
                constraints.join(", ")
            )
        }
    }
}

/// How the clause opens: `Value '<v>'` for a value it may show, `Value` for one the
/// model marks sensitive, and `Value null` when the member was absent — absence IS
/// what that clause states, so it keeps saying so.
///
/// `withheld` is the violation's own answer to "was this value withheld": the validating
/// walk drops a `@sensitive` member's value as it records the violation, so an empty
/// value half is not by itself evidence that the member was absent. [`is_sensitive`] is
/// the same reading off the PATH, for a violation this service built itself and the
/// framework never walked.
fn value_fragment(path: &str, value: Option<&str>, withheld: bool) -> String {
    match value {
        // A sensitive member's value reaches here as `None`, so the two are told apart by
        // the flag rather than by the absence: only an absent member states `null`.
        None if withheld => "Value".to_string(),
        // A violation this service built itself carries the value it was about, and a
        // `@sensitive` member's is still never stated: the path is read for the trait.
        _ if is_sensitive(path) => "Value".to_string(),
        None => "Value null".to_string(),
        Some(shown) => format!("Value '{shown}'"),
    }
}

/// Whether the member at `path` is one the model marks `@sensitive`.
///
/// The member a clause is about is [`member_of`] the path, so an element of a sensitive
/// list member counts as that member and a value inside a struct element counts as its
/// own member.
fn is_sensitive(path: &str) -> bool {
    SENSITIVE_MEMBERS.contains(&member_of(path))
}

/// The requirement a constraint class states.
///
/// The framework renders a clause, not a requirement, so the requirement is taken from
/// a rendering of `kind` with NO value and an EMPTY path: every word of that sentence is
/// then the framework's own or the model's, and none of it is anything a caller sent.
/// Rendering the violation as it arrived and cutting the sentence up would be a defect:
/// a value carrying the separator would splice itself into the requirement — and on a
/// `@sensitive` member that is exactly the value this renderer withholds.
///
/// A `@pattern` is reported from `source`: the model's trait restated as the expression
/// this API states ([`runtime_pattern`]), or the expression one of this service's own
/// checks applied, as written — the anchors dropped either way, because Smithy pattern
/// semantics are a find and an anchor is not part of what was applied.
fn requirement_text(kind: ViolationKind, source: PatternSource) -> String {
    let rendered = Violation {
        path: String::new(),
        kind,
        value: None,
        sensitive: false,
    }
    .message();
    let requirement = rendered
        .split_once(CONSTRAINT_SEPARATOR)
        .map_or(rendered.as_str(), |(_, requirement)| requirement);
    match requirement.strip_prefix(PATTERN_REQUIREMENT) {
        Some(pattern) => {
            let unanchored = unanchored(pattern);
            let reported = match source {
                PatternSource::ModelTrait => runtime_pattern(&unanchored),
                PatternSource::Applied => unanchored,
            };
            format!("{PATTERN_REQUIREMENT}{reported}")
        }
        None => requirement.to_string(),
    }
}

/// A `@pattern` without the anchors the model writes around it: Smithy pattern semantics
/// are a find, so an anchor is not part of the expression being applied and is not
/// reported.
fn unanchored(pattern: &str) -> String {
    let unanchored = pattern.strip_prefix('^').unwrap_or(pattern);
    // Only an ANCHOR is dropped: a trailing `\$` is an escaped dollar sign the
    // expression matches literally, so that `$` stays. The run of backslashes before it
    // decides — an odd number escapes it, an even number (including none) leaves it the
    // anchor.
    match unanchored.strip_suffix('$') {
        Some(body) if body.chars().rev().take_while(|c| *c == '\\').count() % 2 == 0 => {
            body.to_string()
        }
        _ => unanchored.to_string(),
    }
}

/// A `@pattern` of the MODEL as the FRAMEWORK's own refusal states it.
///
/// Two of this model's expressions are not the ones the framework's refusal quotes, because
/// they are not the ones held against the value by the time it is refused:
///
/// * an ARN pattern spells the partition as a wildcard admitting any string of lower-case
///   letters after `aws`, while this API applies — and states — the partition GRAMMAR, which
///   is every published partition name and nothing else
///   ([`crate::state::applied_constraints`]);
/// * the sensitive TEXT class is stated with the Unicode FORMAT category, the class this API
///   applies to such text ([`RUNTIME_TEXT_CLASS`]); the narrower class the model snapshot
///   spells is applied to one member only — the value a listing SEARCHES records by — and
///   that stage states its own expression rather than a model trait.
///
/// A clause from one of THIS service's checks states the expression that check wrote
/// ([`PatternSource::Applied`]), so neither substitution applies to it.
fn runtime_pattern(pattern: &str) -> String {
    pattern
        .replace(MODEL_PARTITION_WILDCARD, RUNTIME_PARTITION_FORM)
        .replace(MODEL_TEXT_CLASS, RUNTIME_TEXT_CLASS)
}

/// The list member an element-level violation belongs to, or `None` when the violation is
/// not one on a scalar element of such a member.
///
/// The member's OWN path, however deeply inside the input it sits: an element of a list
/// nested in a structure belongs to that nested member
/// (`networkConfiguration.apiAllowSourceIps`), which is the path a clause about it names.
///
/// A violation inside a STRUCT element keeps its own deeper path
/// (`<list>.<n>.member.<member>`) and so is not matched here: the constraint it failed is
/// that member's, not the list's.
fn element_list_member(path: &str) -> Option<&str> {
    let element = path.strip_suffix(COLLECTION_STEP)?.strip_suffix('.')?;
    let (member, index) = element.rsplit_once('.')?;
    index.parse::<usize>().ok()?;
    Some(member)
}

/// Every constraint the element shape of the list member `name` declares, worded as the
/// clauses the composite requirement lists, or `None` when this service's model does not
/// describe one set for it.
///
/// Read off the model-derived schema: codegen attaches a collection member's element
/// constraints to that member as an `ElementConstraintsTrait`, which is where the
/// boundary validator reads them too, so this cannot state a bound the validator does
/// not enforce. The order is the one the service reports: the length maximum, the length
/// minimum, the numeric bounds, the pattern, the value set, and last that an element
/// must not be null — which every element shape requires and no trait records.
///
/// Resolved by member NAME across every schema a request is checked against
/// ([`constrained_schemas`]), because `override_refusal` sees the violations and not the
/// operation they came from (`Refusal::Invalid` carries no schema). So a name that two
/// shapes declare with DIFFERENT element constraints is refused here rather than guessed
/// at: the violation then keeps its own per-element clause, which is never wrong, instead
/// of a composite that could state a bound this operation does not enforce. Today no name
/// in this model is declared twice with different element constraints, and nothing
/// silently relies on that.
///
/// `pub` because `tests/all/error_message_rules.rs` audits it against the model: every
/// list member whose elements the model constrains has to resolve here, or that member
/// silently loses rule 3.
pub fn element_constraint_clauses(name: &str) -> Option<Vec<String>> {
    let mut resolved: Option<Vec<String>> = None;
    for input in constrained_schemas() {
        let member = input.members().iter().find(|member| {
            matches!(member.shape_type(), ShapeType::List)
                && member
                    .member_name()
                    .is_some_and(|member_name| path::member(member_name) == name)
        });
        let Some(traits) = member
            .and_then(|member| member.traits())
            .and_then(|traits| traits.get(&ElementConstraintsTrait::TRAIT_ID))
            .and_then(|wrapper| wrapper.as_any().downcast_ref::<ElementConstraintsTrait>())
            .map(ElementConstraintsTrait::inner)
        else {
            continue;
        };

        let mut clauses = Vec::new();
        if let Some(length) = traits
            .get(&LengthTrait::TRAIT_ID)
            .and_then(|found| found.as_any().downcast_ref::<LengthTrait>())
        {
            if let Some(max) = length.max {
                clauses.push(requirement_text(
                    ViolationKind::MaxLength(max),
                    PatternSource::ModelTrait,
                ));
            }
            if let Some(min) = length.min {
                clauses.push(requirement_text(
                    ViolationKind::MinLength(min),
                    PatternSource::ModelTrait,
                ));
            }
        }
        if let Some(range) = traits
            .get(&RangeTrait::TRAIT_ID)
            .and_then(|found| found.as_any().downcast_ref::<RangeTrait>())
        {
            if let Some(max) = range.max {
                clauses.push(requirement_text(
                    ViolationKind::MaxValue(bound(max)),
                    PatternSource::ModelTrait,
                ));
            }
            if let Some(min) = range.min {
                clauses.push(requirement_text(
                    ViolationKind::MinValue(bound(min)),
                    PatternSource::ModelTrait,
                ));
            }
        }
        if let Some(pattern) = traits
            .get(&PatternTrait::TRAIT_ID)
            .and_then(|found| found.as_any().downcast_ref::<PatternTrait>())
        {
            clauses.push(requirement_text(
                ViolationKind::Pattern(pattern.regex.to_string()),
                PatternSource::ModelTrait,
            ));
        }
        if let Some(values) = traits
            .get(&EnumTrait::TRAIT_ID)
            .and_then(|found| found.as_any().downcast_ref::<EnumTrait>())
        {
            clauses.push(requirement_text(
                ViolationKind::EnumValue(
                    values
                        .values
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect(),
                ),
                PatternSource::ModelTrait,
            ));
        }
        // An element shape whose only constraint is one no trait here describes
        // (`@uniqueItems`, say, which bounds the LIST and not its elements) has no
        // element constraint set to compose, so its violations keep their own clause.
        if clauses.is_empty() {
            continue;
        }
        clauses.push(requirement_text(
            ViolationKind::MissingRequiredMember,
            PatternSource::ModelTrait,
        ));
        match &resolved {
            // Two inputs declaring this name with different element constraints: which
            // one is being validated is not knowable here, so neither is reported.
            Some(first) if *first != clauses => return None,
            Some(_) => {}
            None => resolved = Some(clauses),
        }
    }
    resolved
}

/// A numeric `@range` bound as a requirement states it: an integral bound without a
/// trailing `.0`, a fractional one with its decimals — the rendering the framework uses
/// for the same bound when it reports the violation itself.
fn bound(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}
