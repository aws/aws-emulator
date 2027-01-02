// SPDX-License-Identifier: CC0-1.0

//! How this service states a request it refuses BEFORE any handler runs.
//!
//! A request that breaks a rule the MODEL declares — a `@required` member absent, a value
//! outside a declared `@length`, `@range`, `@pattern` or enum value set — is refused at
//! the boundary, by the framework's own deserializer and constraint walk, before the
//! operation's `handle` is reached. `ValidationException` is a common error of every
//! operation of this service (`smithy_query(query="digest")`), and the model gives it a
//! required `message` plus a `fieldList` of `ValidationExceptionField {path, message}` —
//! the machine-readable half an SDK or a console renders to point at the offending
//! member. The framework's own refusal body carries an error code and a message and
//! nothing else ([`smithy_server_runtime::Refused`]), so a refusal rendered there can
//! never carry that field list.
//!
//! So every modelled operation is served behind [`ModelledValidation`], which collects
//! the violations of a request with the framework's own two steps and answers them in
//! this service's modelled shape, and hands every request it does not refuse to the
//! generated operation unchanged.
//!
//! # How this service words one
//!
//! One envelope sentence over one clause per violation:
//!
//! ```text
//! 1 validation error detected. Value at '/EncryptionAttributes' failed to satisfy constraint: Member must not be null
//! ```
//!
//! The fixed text is `<N> validation error(s) detected. ` followed by the per-field
//! clause, `Value at '<path>' failed to satisfy constraint: <requirement>`. Its variable
//! parts are the violation count, the path — the JSON pointer of the member in the
//! request document, spelled as the MODEL spells that member — and the requirement the
//! member failed. No submitted value is echoed anywhere in it, which is also what keeps a
//! `@sensitive` member (`PlainText`, `CipherText`, a PIN block) out of a refusal. The
//! same clause, without the envelope, is what each `fieldList` entry states about its own
//! member.
//!
//! A clause about a `@length` states one number of the value besides: the LENGTH the check
//! counted, in front of the member —
//!
//! ```text
//! 1 validation error detected. Value with length 33 at '/EncryptedPinBlock' failed to satisfy constraint: Member must have length between 16 and 32, inclusive
//! ```
//!
//! — which is a MEASUREMENT of the caller's value rather than the value itself: the one part
//! of its own input a caller cannot read off the request without re-measuring it, and the
//! one number that says by how much the value overran. It is stated for a `@sensitive`
//! member too, whose value itself is still stated nowhere. A [`Violation`] carries the BOUND
//! that was broken and not the size that broke it, so the number is read off the value
//! ([`::service_common::validation_message::stated_length`], which owns that reading for
//! every service).
//!
//! A `@range` and a `@length` requirement both state the WINDOW the model declares at that
//! member — both bounds, as one inclusive interval — rather than the single bound the value
//! fell outside: what a caller has to satisfy is the interval, and a violation carries only
//! the bound that failed, so the window is read off the MODEL ([`declared_windows`]). A
//! member the model bounds on one side alone keeps the framework's own sentence about that
//! bound.
//!
//! A value outside that window is ONE error: the length is what a caller has to satisfy
//! first, and a member the model bounds by length and by expression at once admits no value
//! of the wrong length whatever its characters are — so the `@pattern` violation the same
//! value raises at the same member is not stated beside the length one ([`stated`]), where it
//! would count a second error the request does not have under a second `fieldList` entry.

use ::service_common::validation::SubmittedEcho;
use aws_smithy_schema::{Schema, ShapeId, TraitMap};
use aws_smithy_schema_server::constraints::{self, LengthTrait, RangeTrait};
use regex_syntax::hir::Look;
use smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, Operation, OperationContext,
    ServerHttpProtocol, Service, Violation, ViolationKind,
};
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::sync::LazyLock;

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// The wire error code this service refuses a request with: its modelled
/// `ValidationException`.
pub(crate) const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `ValidationException`'s modelled `@httpError`
/// (`smithy_query(query="shape",shape="ValidationException")`).
pub(crate) const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The framework's name for a step from a collection into one of its elements, which
/// [`service_common::json_pointer`] consumes: it is the walk's own spelling rather than a
/// member of any shape, so the casing below leaves it alone and lets that module read it.
const COLLECTION_STEP: &str = "member";

/// The path a clause and a `fieldList` entry name the member by: the JSON pointer of that
/// member in the request document.
///
/// The framework spells a violation's path as the dotted, lowerCamel trail of member names
/// it found the value under (`aws_smithy_schema_server::constraints::path`). This service
/// states the same position as a pointer whose segments are the member names as the MODEL
/// spells them — every member of every input shape of this model is PascalCase — so the
/// one thing done here is restoring that casing, segment by segment; the translation from
/// the dotted path to the pointer itself (the collection step, an element's base, the
/// characters a segment escapes) is [`service_common::json_pointer::json_pointer`]'s, which
/// owns that rule for every service.
///
/// A segment that is an element position is left as it is for that module to renumber, and
/// so is the collection step it reads. No input shape of this model carries a map, so no
/// segment of a path here is a key the caller chose — one that would have to be kept
/// exactly as sent rather than re-cased.
///
/// The casing is applied to the segment rather than looked up on the schema because a
/// member schema carries its own name and nothing of the shape it targets
/// ([`::aws_smithy_schema::Schema::member_name`]), so a NESTED member's modelled spelling
/// is not reachable from the operation's input schema at all — and the rule holds for
/// every member of every input shape of this model, which the suite's table pins across
/// operations and depths.
fn pointer(path: &str) -> String {
    let dotted: Vec<String> = path
        .split('.')
        .map(|segment| {
            if segment == COLLECTION_STEP || segment.bytes().all(|byte| byte.is_ascii_digit()) {
                return segment.to_string();
            }
            let mut characters = segment.chars();
            match characters.next() {
                Some(first) => first
                    .to_uppercase()
                    .chain(characters)
                    .collect::<String>(),
                None => segment.to_string(),
            }
        })
        .collect();
    ::service_common::json_pointer::json_pointer(&dotted.join("."))
}

/// The constraint half of a clause: what the value failed, as the validation framework
/// words it — except for a `@range` and a `@length`, where it states the whole window the
/// model declares.
///
/// The sentence itself is the framework's own, read back out of the clause it renders for
/// that violation class rather than restated here, so a requirement this service states
/// and one the framework states are the same sentence — and a class added upstream is
/// worded rather than unhandled.
///
/// A `@pattern` requirement quotes the expression AS THE MODEL STATES IT, anchoring
/// included: the pattern is part of the refusal's fixed text, and a client that re-validates
/// locally with the expression it read out of the message has to be handed the one the model
/// declares rather than a rewriting of it.
///
/// A value outside a `@range` or a `@length` states the interval the model declares at
/// `path`'s member: the framework's clause names the one bound the violation carries, and
/// what the member admits is the window between both of them. `input_schema` is the schema
/// of the operation's own input where one is in reach, which is what a TOP-LEVEL member's
/// window is read off; `None` leaves every window to be read off the model's nested shapes
/// ([`declared_windows`]).
fn requirement(input_schema: Option<&Schema>, path: &str, kind: &ViolationKind) -> String {
    let window = match kind {
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_) => {
            range_window(input_schema, path).map(|(min, max)| {
                format!(
                    "Member must be between {} and {}, inclusive",
                    bound(min),
                    bound(max)
                )
            })
        }
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) => length_window(
            input_schema,
            path,
        )
        .map(|(min, max)| format!("Member must have length between {min} and {max}, inclusive")),
        _ => None,
    };
    match window {
        Some(window) => window,
        None => ::service_common::validation_message::requirement(kind.clone()),
    }
}

/// The two-sided `@range` interval the model declares at the member `path` names, or `None`
/// when the model bounds that member on one side only — or when it is no member this
/// service can reach the declaration of.
fn range_window(input_schema: Option<&Schema>, path: &str) -> Option<(f64, f64)> {
    let declared = input_member_window(
        input_schema,
        path,
        &RangeTrait::TRAIT_ID,
        |range: &RangeTrait| Some((range.min?, range.max?)),
    );
    if let Some(declared) = declared {
        return Some(declared);
    }
    declared_window(&RANGE_WINDOWS, path)
}

/// The two-sided `@length` interval the model declares at that member, read the same way:
/// both bounds as one inclusive interval, whichever of them the value fell outside, and
/// whether or not they are the same number — a member the model pins to one exact length
/// states that length as the interval it is.
///
/// `None` for a member the model bounds on one side only, and for one whose declaration is
/// out of reach, where the requirement stays the framework's own sentence about the bound
/// that failed: a smaller statement than the whole window, never a wrong one.
fn length_window(input_schema: Option<&Schema>, path: &str) -> Option<(i64, i64)> {
    let declared = input_member_window(
        input_schema,
        path,
        &LengthTrait::TRAIT_ID,
        |length: &LengthTrait| Some((length.min?, length.max?)),
    );
    if let Some(declared) = declared {
        return Some(declared);
    }
    declared_window(&LENGTH_WINDOWS, path)
}

/// The window the OPERATION's own input schema declares at `path`, for a path that names a
/// member of that input directly.
///
/// The exact reading, and the one that cannot be confused with another member of the same
/// name: a top-level member's own schema carries its constraint traits, and the operation
/// the request addressed is known where the refusal is made. A path with more than one
/// segment names a member of a NESTED shape, which is not reachable from the input schema
/// at all ([`::aws_smithy_schema::Schema::member_name`] carries a member's own name and
/// nothing of the shape it targets), and is read off [`declared_windows`] instead.
fn input_member_window<T: 'static, B>(
    input_schema: Option<&Schema>,
    path: &str,
    id: &ShapeId,
    window: impl Fn(&T) -> Option<B>,
) -> Option<B> {
    let schema = input_schema?;
    if path.contains(PATH_STEP) {
        return None;
    }
    schema
        .members()
        .iter()
        .copied()
        .find(|member| {
            member
                .member_name()
                .is_some_and(|name| constraints::path::member(name) == path)
        })
        .and_then(Schema::traits)
        .and_then(|traits| constraint_trait::<T>(traits, id))
        .and_then(window)
}

/// The window the model's nested shapes declare at the member `path` names: the one
/// recorded under the member's own name QUALIFIED by the shape it was found in, and
/// otherwise the one recorded under that name alone.
///
/// The qualified key is what tells two members of one name apart — this model declares
/// `ApplicationTransactionCounter` as 2..4 on the card data families and as exactly 4 on the
/// EMV derivations, and `UnpredictableNumber` likewise — and it matches wherever the member
/// a path steps through is named after the shape it targets, which is how this model names
/// the members of its attribute unions. Where it does not match, the name alone answers, and
/// a name this model declares with two different windows is recorded under neither.
fn declared_window<B: Copy>(windows: &HashMap<String, B>, path: &str) -> Option<B> {
    let mut segments = path.rsplit(PATH_STEP);
    let leaf = segments.next()?;
    if let Some(parent) = segments.next() {
        if let Some(window) = windows.get(&format!("{parent}{PATH_STEP}{leaf}")) {
            return Some(*window);
        }
    }
    windows.get(leaf).copied()
}

/// The separator the framework's walk writes between the segments of a violation's path.
const PATH_STEP: char = '.';

/// A `@range` bound as a requirement spells it: a whole number without a trailing `.0`,
/// which is what every `@range` of this model declares.
///
/// `{bound:.0}` rather than a cast: a narrowing cast SATURATES, so a bound past the
/// integer type's own range would advertise that type's maximum instead of what the model
/// declares.
fn bound(bound: f64) -> String {
    if bound.fract() == 0.0 && bound.is_finite() {
        format!("{bound:.0}")
    } else {
        format!("{bound}")
    }
}

/// Every two-sided `@range` window this model declares, keyed by the member name the
/// framework's walk reports a violation's path under.
static RANGE_WINDOWS: LazyLock<HashMap<String, (f64, f64)>> = LazyLock::new(|| {
    declared_windows(&RangeTrait::TRAIT_ID, |range: &RangeTrait| {
        Some((range.min?, range.max?))
    })
});

/// Every two-sided `@length` window this model declares, keyed the same way.
static LENGTH_WINDOWS: LazyLock<HashMap<String, (i64, i64)>> = LazyLock::new(|| {
    declared_windows(&LengthTrait::TRAIT_ID, |length: &LengthTrait| {
        Some((length.min?, length.max?))
    })
});

/// Every window the shapes of this model declare at one constraint trait, as `window` reads
/// a declaration of it, keyed by the member name the framework's walk reports a violation's
/// path under — and, beside it, by that name QUALIFIED by the shape the member belongs to.
///
/// Read off the generated schemas rather than restated, so a bound the model changes changes
/// here with it. Keyed by the member NAME because the framework's walk reports a nested
/// member under the trail of names it found the value at, whose leaf is the member's own
/// name.
///
/// The qualified key (`<shape>.<member>`, both as the walk spells a member) is what tells
/// two members of one name apart; [`declared_window`] says when it is the key that answers.
/// A name two of these shapes declare with DIFFERENT windows is left out of the UNQUALIFIED
/// key: a violation's path leaf alone cannot tell those members apart, and the single bound
/// the violation carries is a smaller statement, never a wrong one. [`tests`] pins the
/// windows this yields, so a model change that re-used a name would show up there rather
/// than advertising another member's interval.
fn declared_windows<T: 'static, B: Copy + PartialEq>(
    id: &ShapeId,
    window: impl Fn(&T) -> Option<B>,
) -> HashMap<String, B> {
    let mut windows: HashMap<String, B> = HashMap::new();
    let mut ambiguous: HashSet<String> = HashSet::new();
    let mut qualified: HashMap<String, B> = HashMap::new();
    for schema in constrained_shapes() {
        let shape = constraints::path::member(schema.shape_id().shape_name());
        for member in schema.members() {
            let (Some(name), Some(traits)) = (member.member_name(), member.traits()) else {
                continue;
            };
            let Some(declared) = constraint_trait::<T>(traits, id).and_then(&window) else {
                continue;
            };
            let path = constraints::path::member(name);
            qualified.insert(format!("{shape}{PATH_STEP}{path}"), declared);
            match windows.get(&path) {
                Some(already) if *already != declared => {
                    ambiguous.insert(path);
                }
                _ => {
                    windows.insert(path, declared);
                }
            }
        }
    }
    windows.retain(|path, _| !ambiguous.contains(path));
    windows.extend(qualified);
    windows
}

/// One constraint trait off a trait map, downcast to the type that carries its bounds.
fn constraint_trait<'map, T: 'static>(traits: &'map TraitMap, id: &ShapeId) -> Option<&'map T> {
    traits.get(id)?.as_any().downcast_ref::<T>()
}

/// Every shape an operation input of this model reaches, as the generated schema statics:
/// the shapes whose members carry the `@length` and `@range` windows a clause states.
///
/// ENUMERATED rather than walked: codegen attaches a member's own constraint traits to its
/// member schema, but a member schema carries no link to the schema of the shape it
/// TARGETS, so the shapes nested under an input cannot be reached from that input's schema
/// at runtime.
///
/// Source: the fifteen operation inputs of this service (`smithy_query(query="digest")`)
/// and every structure and union their members target, which is the set of input shapes
/// `src/ops/types/` declares. A shape missing from this list states the bound that failed
/// rather than a wrong window, and [`tests`] pins the windows this list yields.
fn constrained_shapes() -> Vec<&'static Schema> {
    use crate::ops::types as t;
    vec![
        // The operation inputs.
        t::DECRYPT_DATA_INPUT_SCHEMA,
        t::ENCRYPT_DATA_INPUT_SCHEMA,
        t::GENERATE_AS2805_KEK_VALIDATION_INPUT_SCHEMA,
        t::GENERATE_AUTH_REQUEST_CRYPTOGRAM_INPUT_SCHEMA,
        t::GENERATE_CARD_VALIDATION_DATA_INPUT_SCHEMA,
        t::GENERATE_MAC_INPUT_SCHEMA,
        t::GENERATE_MAC_EMV_PIN_CHANGE_INPUT_SCHEMA,
        t::GENERATE_PIN_DATA_INPUT_SCHEMA,
        t::RE_ENCRYPT_DATA_INPUT_SCHEMA,
        t::TRANSLATE_KEY_MATERIAL_INPUT_SCHEMA,
        t::TRANSLATE_PIN_DATA_INPUT_SCHEMA,
        t::VERIFY_AUTH_REQUEST_CRYPTOGRAM_INPUT_SCHEMA,
        t::VERIFY_CARD_VALIDATION_DATA_INPUT_SCHEMA,
        t::VERIFY_MAC_INPUT_SCHEMA,
        t::VERIFY_PIN_DATA_INPUT_SCHEMA,
        // The data-encryption attribute sets, which `EncryptData`, `DecryptData` and both
        // legs of `ReEncryptData` reach.
        t::ENCRYPTION_DECRYPTION_ATTRIBUTES_SCHEMA,
        t::RE_ENCRYPTION_ATTRIBUTES_SCHEMA,
        t::SYMMETRIC_ENCRYPTION_ATTRIBUTES_SCHEMA,
        t::ASYMMETRIC_ENCRYPTION_ATTRIBUTES_SCHEMA,
        t::DUKPT_ENCRYPTION_ATTRIBUTES_SCHEMA,
        t::EMV_ENCRYPTION_ATTRIBUTES_SCHEMA,
        t::ZKA_ENCRYPT_ATTRIBUTES_SCHEMA,
        t::ZKA_DECRYPT_ATTRIBUTES_SCHEMA,
        t::WRAPPED_KEY_SCHEMA,
        t::WRAPPED_KEY_MATERIAL_SCHEMA,
        t::ECDH_DERIVATION_ATTRIBUTES_SCHEMA,
        // The card data families.
        t::CARD_GENERATION_ATTRIBUTES_SCHEMA,
        t::CARD_VERIFICATION_ATTRIBUTES_SCHEMA,
        t::AMEX_CARD_SECURITY_CODE_VERSION1_SCHEMA,
        t::AMEX_CARD_SECURITY_CODE_VERSION2_SCHEMA,
        t::CARD_VERIFICATION_VALUE1_SCHEMA,
        t::CARD_VERIFICATION_VALUE2_SCHEMA,
        t::CARD_HOLDER_VERIFICATION_VALUE_SCHEMA,
        t::DYNAMIC_CARD_VERIFICATION_CODE_SCHEMA,
        t::DYNAMIC_CARD_VERIFICATION_VALUE_SCHEMA,
        t::DISCOVER_DYNAMIC_CARD_VERIFICATION_CODE_SCHEMA,
        // The MAC attribute sets.
        t::MAC_ATTRIBUTES_SCHEMA,
        t::MAC_ALGORITHM_EMV_SCHEMA,
        t::MAC_ALGORITHM_DUKPT_SCHEMA,
        t::MAC_ALGORITHM_ZKA_GENERATE_SCHEMA,
        t::MAC_ALGORITHM_ZKA_VERIFY_SCHEMA,
        t::SESSION_KEY_DERIVATION_VALUE_SCHEMA,
        // The EMV session key derivations, which the cryptogram and MAC operations reach.
        t::SESSION_KEY_DERIVATION_SCHEMA,
        t::SESSION_KEY_EMV_COMMON_SCHEMA,
        t::SESSION_KEY_MASTERCARD_SCHEMA,
        t::SESSION_KEY_EMV2000_SCHEMA,
        t::SESSION_KEY_AMEX_SCHEMA,
        t::SESSION_KEY_VISA_SCHEMA,
        t::SESSION_KEY_UNION_PAY_SCHEMA,
        t::CRYPTOGRAM_AUTH_RESPONSE_SCHEMA,
        t::CRYPTOGRAM_VERIFICATION_ARPC_METHOD1_SCHEMA,
        t::CRYPTOGRAM_VERIFICATION_ARPC_METHOD2_SCHEMA,
        // The PIN data attribute sets.
        t::PIN_GENERATION_ATTRIBUTES_SCHEMA,
        t::PIN_VERIFICATION_ATTRIBUTES_SCHEMA,
        t::VISA_PIN_SCHEMA,
        t::VISA_PIN_VERIFICATION_VALUE_SCHEMA,
        t::VISA_PIN_VERIFICATION_SCHEMA,
        t::IBM3624_PIN_OFFSET_SCHEMA,
        t::IBM3624_NATURAL_PIN_SCHEMA,
        t::IBM3624_RANDOM_PIN_SCHEMA,
        t::IBM3624_PIN_FROM_OFFSET_SCHEMA,
        t::IBM3624_PIN_VERIFICATION_SCHEMA,
        t::STORED_PIN_BLOCK_VERIFICATION_SCHEMA,
        t::DUKPT_ATTRIBUTES_SCHEMA,
        // The PIN translation attribute sets.
        t::TRANSLATION_ISO_FORMATS_SCHEMA,
        t::TRANSLATION_PIN_DATA_ISO_FORMAT034_SCHEMA,
        t::TRANSLATION_PIN_DATA_ISO_FORMAT1_SCHEMA,
        t::TRANSLATION_PIN_DATA_AS2805_FORMAT0_SCHEMA,
        t::DUKPT_DERIVATION_ATTRIBUTES_SCHEMA,
        t::AS2805_PEK_DERIVATION_ATTRIBUTES_SCHEMA,
        t::INCOMING_ZKA_PEK_DERIVATION_ATTRIBUTES_SCHEMA,
        t::OUTGOING_ZKA_PEK_DERIVATION_ATTRIBUTES_SCHEMA,
        // The EMV PIN change derivations.
        t::DERIVATION_METHOD_ATTRIBUTES_SCHEMA,
        t::EMV_COMMON_ATTRIBUTES_SCHEMA,
        t::AMEX_ATTRIBUTES_SCHEMA,
        t::CURRENT_PIN_ATTRIBUTES_SCHEMA,
        t::VISA_ATTRIBUTES_SCHEMA,
        t::EMV2000_ATTRIBUTES_SCHEMA,
        t::MASTER_CARD_ATTRIBUTES_SCHEMA,
        // The AS2805 key exchange and the key material translation.
        t::AS2805_KEK_VALIDATION_TYPE_SCHEMA,
        t::KEK_VALIDATION_REQUEST_SCHEMA,
        t::KEK_VALIDATION_RESPONSE_SCHEMA,
        t::INCOMING_KEY_MATERIAL_SCHEMA,
        t::INCOMING_DIFFIE_HELLMAN_TR31_KEY_BLOCK_SCHEMA,
        t::DIFFIE_HELLMAN_DERIVATION_DATA_SCHEMA,
        t::OUTGOING_KEY_MATERIAL_SCHEMA,
        t::OUTGOING_TR31_KEY_BLOCK_SCHEMA,
    ]
}

/// The clause one violation states: what it names of the value, the member's pointer and
/// the requirement it failed.
///
/// It names the member and the rule, and never the value that broke it: the value is the
/// caller's own input, several of this service's members are `@sensitive`, and AWS's
/// clause for this service carries no echo of it either. The one exception is the one
/// MEASUREMENT of that value a `@length` clause states ([`subject`]).
fn clause(input_schema: Option<&Schema>, violation: &Violation, echo: &SubmittedEcho) -> String {
    format!(
        "{}at '{}' failed to satisfy constraint: {}",
        subject(violation, echo),
        pointer(&violation.path),
        requirement(input_schema, &violation.path, &violation.kind)
    )
}

/// What a clause names before the member: for a `@length` violation the LENGTH that check
/// counted, and for every other class nothing of the value at all.
///
/// The number is a measurement of the caller's value and not the value itself — the one part
/// of its own input a caller cannot read off the request without re-measuring it, and the
/// one number that says by how much the value overran — so it is stated even for a
/// `@sensitive` member, whose value itself is never stated anywhere.
///
/// `@length` counts a string's characters, a collection's elements and a blob's bytes, and a
/// [`Violation`] carries the BOUND that was broken rather than the size that broke it, so the
/// number is read off the value by
/// [`::service_common::validation_message::stated_length`], which owns that reading for every
/// service; a value nothing at hand measures states no length rather than a number nothing
/// counted.
fn subject(violation: &Violation, echo: &SubmittedEcho) -> String {
    match ::service_common::validation_message::stated_length(violation, echo) {
        Some(length) => format!("Value with length {length} "),
        None => "Value ".to_string(),
    }
}

/// The violations a refusal STATES, of the ones the validating walk collected: where a
/// member's value fell outside the `@length` window the model declares at it AND its
/// `@pattern` admits no value of the size that was sent, the length is the one thing it is
/// refused on, so the `@pattern` violation the same value raised at the same member is
/// dropped.
///
/// Such a pair is one defect stated twice. The expression of a member whose admissible sizes
/// it pins — one that spells out how many characters a value has, as the hexadecimal
/// initialization vector's alternatives do — rejects a value of the wrong size for being the
/// wrong size and for nothing else, so a clause quoting it adds no requirement the length
/// clause has not already stated, while it does add an error the request does not have, an
/// entry to the `fieldList` and a count to the envelope that is not the number of members at
/// fault.
///
/// Everything else is kept as the walk found it, since each is a fault of its own:
///
/// * a value whose size the expression DOES admit — one of an admissible size whose
///   characters it rejects, and one of an inadmissible size under an expression that bounds
///   no size at all — keeps its `@pattern` clause beside whatever else it broke;
/// * a violation of any class at ANOTHER member is stated beside the length one, because
///   this is about one member's own value and not about the request;
/// * a value nothing at hand measures states its `@pattern` clause, because whether the size
///   is the reason cannot be decided without the value.
///
/// The size compared is the one the length clause itself states
/// ([`::service_common::validation_message::stated_length`], which answers for a `@length`
/// violation alone), so the suppression holds wherever that clause can name a length — the
/// request's own echo, and the validating walk's record of the value where the refusal seam
/// holds no request — and is declined wherever the clause names none.
fn stated(violations: &[(Violation, SubmittedEcho)]) -> Vec<&(Violation, SubmittedEcho)> {
    let measured: HashMap<&str, usize> = violations
        .iter()
        .filter_map(|(violation, echo)| {
            let size = ::service_common::validation_message::stated_length(violation, echo)?;
            Some((violation.path.as_str(), size))
        })
        .collect();
    violations
        .iter()
        .filter(|(violation, _)| match &violation.kind {
            ViolationKind::Pattern(expression) => !measured
                .get(violation.path.as_str())
                .is_some_and(|size| sized_out(expression, *size)),
            _ => true,
        })
        .collect()
}

/// Whether `expression` admits NO value of the size the caller sent, which is what makes a
/// `@pattern` violation the same statement as the `@length` violation beside it.
///
/// Read off the expression's own syntax — the sizes its matches can have
/// (`regex_syntax::hir::Properties`) — rather than off its text: an expression is a value of
/// a language with a parser, and what a clause needs to know about it is a property of what
/// it matches. The expression parsed here is the one the MODEL declares at that member,
/// carried on the violation the validating walk recorded, and never anything the caller sent;
/// it is parsed and not compiled or run.
///
/// Both readings are made only where they hold. A value SHORTER than the shortest match the
/// expression has cannot contain one wherever it is looked for, so that one stands for any
/// expression. A value LONGER than the longest only fails for its size when the expression
/// has to match the value END TO END, which is the one the model declares at the members
/// bounded this way; an unanchored expression is satisfied by a long value that carries a
/// match somewhere inside it, so its longest match says nothing about the value's size.
///
/// `false` — the fail-safe direction, which keeps the clause — for an expression that does
/// not parse: a clause too many states a requirement that holds, where one too few drops one
/// the caller has to satisfy.
///
/// `sent` is the size the length clause states, which is the count `@length` counts: a
/// string's characters. The sizes the parser derives are byte counts of a match, and the two
/// agree for every member this model bounds both ways, since each of those expressions admits
/// ASCII alone.
fn sized_out(expression: &str, sent: usize) -> bool {
    let Ok(parsed) = ::regex_syntax::parse(expression) else {
        return false;
    };
    let matched = parsed.properties();
    let shorter = matched.minimum_len().is_some_and(|shortest| sent < shortest);
    let end_to_end = matched.look_set_prefix().contains(Look::Start)
        && matched.look_set_suffix().contains(Look::End);
    let longer = end_to_end && matched.maximum_len().is_some_and(|longest| sent > longest);
    shorter || longer
}

/// The modelled `ValidationException` for a set of boundary violations, each paired with
/// how a clause can state the value it is about: the envelope sentence over every clause,
/// and one `fieldList` entry per violated member.
///
/// What this service's own recording pins is the SINGLE-violation envelope, including the
/// `detected.` that ends it. The count word and the clause separator for several
/// violations are the validation framework's own, read off
/// [`::aws_smithy_schema_server::constraints::envelope`] — which pluralises `validation
/// error` to `validation errors` and joins the clauses with `; ` — so a refusal of two
/// members is stated the way a refusal of one is, rather than in a format invented here.
///
/// The violations it states are the ones [`stated`] keeps of those the walk collected, so
/// the count the envelope opens with is the number of clauses that follow it.
///
/// `None` when there is nothing to state, i.e. no violation.
pub(crate) fn boundary_exception(
    input_schema: Option<&Schema>,
    violations: &[(Violation, SubmittedEcho)],
) -> Option<ValidationException> {
    let violations = stated(violations);
    if violations.is_empty() {
        return None;
    }
    let clauses: Vec<String> = violations
        .iter()
        .map(|(violation, echo)| clause(input_schema, violation, echo))
        .collect();
    let message = match clauses.len() {
        1 => format!("1 validation error detected. {}", clauses[0]),
        n => format!("{n} validation errors detected. {}", clauses.join("; ")),
    };
    let field_list = violations
        .iter()
        .zip(clauses)
        .map(|((violation, _), clause)| ValidationExceptionField {
            path: pointer(&violation.path),
            message: clause,
        })
        .collect();
    Some(ValidationException {
        message,
        field_list: Some(field_list),
    })
}

/// The same refusal for violations reached with no request beside them — the refusal seam
/// ([`crate::service`]'s `override_refusal`), which is handed the violations alone.
///
/// A clause then states the length only where the validating walk's own record of the value
/// carries it, which is every member the model does not mark `@sensitive`: the walk drops a
/// `@sensitive` value as it records the violation, and this seam has no request to re-read it
/// from. A top-level member's window is read off the model's nested shapes rather than off
/// the operation's own input, which is not in reach there either.
pub(crate) fn seam_exception(violations: &[Violation]) -> Option<ValidationException> {
    let stated: Vec<(Violation, SubmittedEcho)> = violations
        .iter()
        .cloned()
        .map(|violation| (violation, SubmittedEcho::Unrendered))
        .collect();
    boundary_exception(None, &stated)
}

/// The synthetic error shape a request the codec could not read is answered in.
///
/// Deliberately in the `smithy.framework` namespace, as the scaffold's own synthetic
/// shapes are: this is NOT a shape in the service's model, because the failure it reports
/// is not one the model describes — no modelled rule was broken, the request never became
/// a value of a modelled shape at all. The wire error type comes from
/// [`SERIALIZATION_EXCEPTION`] rather than from this id.
static SERIALIZATION_EXCEPTION_MESSAGE: ::aws_smithy_schema::Schema =
    ::aws_smithy_schema::Schema::new_member(
        ::aws_smithy_schema::ShapeId::from_static(
            "smithy.framework#SerializationException$message",
            "smithy.framework",
            "message",
        ),
        ::aws_smithy_schema::ShapeType::String,
        "message",
        0,
    );

/// Schema for the synthetic serialization-failure shape. See
/// [`SERIALIZATION_EXCEPTION_MESSAGE`].
static SERIALIZATION_EXCEPTION_SCHEMA: ::aws_smithy_schema::Schema =
    ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "smithy.framework#SerializationException",
            "smithy.framework",
            "SerializationException",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        &[&SERIALIZATION_EXCEPTION_MESSAGE],
    );

/// The wire error type a request the codec could not read is announced with.
///
/// restJson1 resolves the error CLASS from `x-amzn-errortype`, which is how an SDK picks
/// the exception it raises, so this value is part of the refusal's contract: a request
/// whose JSON does not fit the modelled shapes failed to deserialize, and is announced as
/// the framework failure it is rather than as the operation's modelled
/// `ValidationException`, which says that a value broke a modelled rule.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The status a serialization failure is refused with: the request is the caller's to
/// fix, and nothing about it is retryable.
const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// The payload of a serialization failure: what the codec could not read.
#[derive(Debug, Clone)]
struct SerializationException {
    message: String,
}

impl ::aws_smithy_schema::serde::SerializableStruct for SerializationException {
    fn serialize_members(
        &self,
        serializer: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
        serializer.write_string(&SERIALIZATION_EXCEPTION_MESSAGE, self.message.as_str())
    }
}

/// One refusal as the wrapper states it: the modelled `ValidationException` for a value
/// that broke a modelled rule, the synthetic serialization failure for a request that
/// never became a value. Kept together so both are serialized through the one call that
/// renders an error in this service's protocol.
enum Stated {
    /// The modelled `ValidationException`, with its `fieldList`.
    Modelled(ValidationException),
    /// The synthetic serialization failure.
    Unreadable(SerializationException),
}

impl Stated {
    /// The payload to serialize.
    fn as_serializable(&self) -> &dyn ::aws_smithy_schema::serde::SerializableStruct {
        match self {
            Self::Modelled(modelled) => modelled,
            Self::Unreadable(unreadable) => unreadable,
        }
    }

    /// The schema that payload serializes against.
    fn schema(&self) -> &'static ::aws_smithy_schema::Schema {
        match self {
            Self::Modelled(_) => &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
            Self::Unreadable(_) => &SERIALIZATION_EXCEPTION_SCHEMA,
        }
    }
}

/// The modelled-refusal wrapper for EVERY operation this service serves.
///
/// `ValidationException` is a common error of this service — the model declares it on all
/// fifteen operations — so every operation states a request refused before its handler ran
/// the same way, and there is no operation whose boundary refusal may answer in the
/// framework's envelope instead. An operation added to the model later is wrapped by
/// adding one line here.
pub(crate) fn modelled_validation_table<Eng: Send + Sync + 'static>(
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut refusals: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
    register::<crate::ops::decrypt_data::DecryptData<Eng>>(&mut refusals);
    register::<crate::ops::encrypt_data::EncryptData<Eng>>(&mut refusals);
    register::<crate::ops::generate_as2805_kek_validation::GenerateAs2805KekValidation<Eng>>(
        &mut refusals,
    );
    register::<crate::ops::generate_auth_request_cryptogram::GenerateAuthRequestCryptogram<Eng>>(
        &mut refusals,
    );
    register::<crate::ops::generate_card_validation_data::GenerateCardValidationData<Eng>>(
        &mut refusals,
    );
    register::<crate::ops::generate_mac::GenerateMac<Eng>>(&mut refusals);
    register::<crate::ops::generate_mac_emv_pin_change::GenerateMacEmvPinChange<Eng>>(
        &mut refusals,
    );
    register::<crate::ops::generate_pin_data::GeneratePinData<Eng>>(&mut refusals);
    register::<crate::ops::re_encrypt_data::ReEncryptData<Eng>>(&mut refusals);
    register::<crate::ops::translate_key_material::TranslateKeyMaterial<Eng>>(&mut refusals);
    register::<crate::ops::translate_pin_data::TranslatePinData<Eng>>(&mut refusals);
    register::<crate::ops::verify_auth_request_cryptogram::VerifyAuthRequestCryptogram<Eng>>(
        &mut refusals,
    );
    register::<crate::ops::verify_card_validation_data::VerifyCardValidationData<Eng>>(
        &mut refusals,
    );
    register::<crate::ops::verify_mac::VerifyMac<Eng>>(&mut refusals);
    register::<crate::ops::verify_pin_data::VerifyPinData<Eng>>(&mut refusals);
    refusals
}

/// Register one operation's modelled-refusal wrapper under the key the model names that
/// operation by, read off the operation itself so the table cannot be keyed by a
/// hand-typed name that drifts from the model.
fn register<Op: Operation>(refusals: &mut HashMap<&'static str, Box<dyn ErasedOperation>>) {
    refusals.insert(Op::NAME, Box::new(ModelledValidation::<Op>::new()));
}

/// One modelled operation, served so that a request refused BEFORE its handler runs is
/// answered in this service's modelled `ValidationException` — with the `fieldList` the
/// model declares — rather than in the framework's refusal body, which carries an error
/// code and a `message` and nothing else.
///
/// Zero-sized: the wrapper holds no engine and no operation instance. It carries the
/// operation TYPE, which is all it needs — the input shape to read the request into and
/// the input `Schema` to read it against — and hands a request the model accepts to the
/// one operation instance the generated routing table built from the shared engine. There
/// is therefore no second instance of any operation and no second store.
///
/// A request this wrapper does not refuse is READ TWICE, once here and once in the
/// operation's own sequence, because the framework hands no already-built input to an
/// operation. That cost is deliberate and bounded by the body limits the framework
/// already enforces; it is what buys the refusal a shape only the handler side could
/// otherwise have.
struct ModelledValidation<Op> {
    operation: PhantomData<fn() -> Op>,
}

impl<Op> ModelledValidation<Op> {
    const fn new() -> Self {
        Self {
            operation: PhantomData,
        }
    }
}

impl<Op: Operation> ErasedOperation for ModelledValidation<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            let started = std::time::Instant::now();
            // The protocol is read, used and dropped inside this one block:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let refused = {
                let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
                let stated = match boundary_of::<Op>(protocol, req) {
                    Boundary::Accepted => None,
                    Boundary::Violated(violations) => {
                        boundary_exception(Some(Op::INPUT_SCHEMA), &violations).map(|modelled| {
                            (
                                Stated::Modelled(modelled),
                                VALIDATION_EXCEPTION,
                                VALIDATION_EXCEPTION_STATUS,
                            )
                        })
                    }
                    Boundary::Unreadable(detail) => Some((
                        Stated::Unreadable(SerializationException { message: detail }),
                        SERIALIZATION_EXCEPTION,
                        SERIALIZATION_EXCEPTION_STATUS,
                    )),
                };
                match stated {
                    Some((stated, code, status)) => match protocol.serialize_error(
                        stated.as_serializable(),
                        stated.schema(),
                        code,
                        status,
                    ) {
                        Ok(response) => Some((response, code, status)),
                        // A refusal that will not serialize leaves the request to the
                        // framework, which refuses it in its own envelope — the very
                        // divergence this wrapper removes, so it is logged rather than
                        // passed over silently.
                        Err(error) => {
                            tracing::warn!(
                                operation = Op::NAME,
                                %error,
                                "this service's modelled refusal would not serialize; it \
                                 falls back to the framework's own envelope"
                            );
                            None
                        }
                    },
                    None => None,
                }
            };
            if let Some((response, code, status)) = refused {
                // The row the framework sequence would have recorded for this request, so
                // a refused one is not a hole in the telemetry series.
                record_refusal::<Op>(ctx, started.elapsed(), status, code);
                return response;
            }
            // Nothing to state: the request is served by the generated operation, which
            // runs the whole framework sequence (deserialize, validate, handle, serialize)
            // plus its telemetry over the same bytes. Reached through the routing table
            // rather than through `override_operation`, which would route straight back
            // here.
            match svc.definition().routing_table().get(Op::NAME) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable in practice: this wrapper is only reachable under the key
                // the generated table registered. Answer the framework's own
                // no-such-operation response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the request's
    /// routing key names (the generated table's instance), which is what the model bakes
    /// them on, so wrapping an operation cannot change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// What the boundary made of a request: the two refusal CLASSES it tells apart, and the
/// request it accepts.
///
/// The two classes are answered in different error channels because they are different
/// failures. A request that was READ and then broke a rule the model declares is the
/// modelled `ValidationException`. A request the codec could not read into the modelled
/// input shape at all — a member whose JSON type is not the modelled one, a body that is
/// not the document the protocol expects — broke no modelled rule: nothing of it was ever
/// a value, so it is a SERIALIZATION failure, and the error type a restJson1 client reads
/// out of `x-amzn-errortype` to pick its exception class has to say so.
enum Boundary {
    /// The model accepts the request; the generated operation serves it.
    Accepted,
    /// Values that broke rules the model declares, each paired with how a clause can state
    /// the value it is about.
    Violated(Vec<(Violation, SubmittedEcho)>),
    /// The request could not be read into the modelled input shape; the codec says why.
    Unreadable(String),
}

/// What the boundary makes of `req` for `Op`, by the framework's OWN walk.
///
/// This is the framework's own code, in its order — read the request into the operation's
/// input shape ([`smithy_server_runtime::DeserializableStruct`]), then run the
/// constraint-trait walk over what was read
/// ([`::aws_smithy_schema_server::constraints::validate`]) — so it cannot find a different
/// violation set from the sequence that follows it. Only the WORDING, the SHAPE and the
/// error TYPE of the answer are this service's.
///
/// [`Boundary::Accepted`] for a request the model accepts, and for a failure the framework
/// detects before the codec is reached (a request the protocol cannot even hand a
/// deserializer for), which keeps the framework's own rendering. `member_name` arrives
/// already spelled as a violation path (`aws_smithy_schema_server::missing_member` applies
/// `constraints::path::member` and each enclosing member prepends its own segment), so it
/// places exactly as a constraint violation's path does.
fn boundary_of<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &aws_smithy_runtime_api::http::Request,
) -> Boundary {
    let Ok(mut deserializer) = protocol.deserialize_input(req, Op::INPUT_SCHEMA) else {
        return Boundary::Accepted;
    };
    let read = <Op::Input as DeserializableStruct>::deserialize(&mut *deserializer);
    drop(deserializer);
    match read {
        Ok(input) => {
            match ::aws_smithy_schema_server::constraints::validate(&input, Op::INPUT_SCHEMA) {
                violations if violations.is_empty() => Boundary::Accepted,
                // Paired with the value each violation is about, re-read from the request
                // this walk already deserialized
                // ([`::service_common::validation::with_submitted_echoes`]), because a
                // `@length` clause states the length that check counted and a violation
                // carries only the bound it broke.
                violations => Boundary::Violated(
                    ::service_common::validation::with_submitted_echoes(
                        violations,
                        &input,
                        Op::INPUT_SCHEMA,
                    ),
                ),
            }
        }
        Err(::aws_smithy_schema::serde::SerdeError::MissingMember { member_name }) => {
            Boundary::Violated(vec![(
                Violation {
                    path: member_name,
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                SubmittedEcho::Absent,
            )])
        }
        Err(error) => Boundary::Unreadable(error.to_string()),
    }
}

/// Record the refusal answered above as the operation row the framework sequence would
/// have recorded, so a request refused by the wrapper is not a hole in the telemetry
/// series: the same classification (from the refusal's status and error shape), the same
/// folded handle (this service's signing name and the operation's own name), and the same
/// already-sanitized request metadata. Everything is gated on a client collecting,
/// exactly as the framework gates it.
fn record_refusal<Op: Operation>(
    ctx: &OperationContext<'_>,
    latency: std::time::Duration,
    status: u16,
    code: &str,
) {
    if !emulator_telemetry::recording_active() {
        return;
    }
    let handle =
        emulator_telemetry::OperationHandle::folded(ctx.identity().signing_name_static(), Op::NAME);
    emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(emulator_telemetry::OperationFailure::classify(status, code)),
        smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers).into_metadata(),
    );
}

#[cfg(test)]
mod tests {
    //! The part of the wording that needs no request: the `@range` and `@length` windows
    //! this model declares, the length a clause states of a value, and the classes whose
    //! sentence stays the framework's. The end-to-end half — which request is refused with
    //! which clause — is `tests/all/refusal_fidelity.rs` and its own sub-suites.

    use super::*;
    use std::collections::BTreeSet;

    /// Every `@range` member of this model states the interval the model declares, whether
    /// the value fell below the minimum or above the maximum.
    ///
    /// Sources: each operation's own signature for `ValidationDataLength` (3..5),
    /// `PinDataLength` (4..12) and `MacLength` (4..32), and
    /// `smithy_query(query="shape",shape="VisaPin")` for `PinVerificationKeyIndex` (0..6).
    ///
    /// The paths are the framework walk's own spelling of a member — lowerCamel, dotted —
    /// which is what [`clause`] is handed and what [`pointer`] then re-cases for the
    /// message.
    #[test]
    fn a_range_member_states_the_window_the_model_declares() {
        use crate::ops::types as t;
        // (case, the operation input in reach, the path the walk reports, the violation it
        // found, the requirement stated)
        let rows: Vec<(&str, Option<&Schema>, &str, ViolationKind, &str)> = vec![
            (
                "a value past the maximum",
                Some(t::GENERATE_CARD_VALIDATION_DATA_INPUT_SCHEMA),
                "validationDataLength",
                ViolationKind::MaxValue("5".to_string()),
                "Member must be between 3 and 5, inclusive",
            ),
            (
                "the same member below the minimum: the same window",
                Some(t::GENERATE_CARD_VALIDATION_DATA_INPUT_SCHEMA),
                "validationDataLength",
                ViolationKind::MinValue("3".to_string()),
                "Member must be between 3 and 5, inclusive",
            ),
            (
                "another operation's own length member",
                Some(t::GENERATE_PIN_DATA_INPUT_SCHEMA),
                "pinDataLength",
                ViolationKind::MaxValue("12".to_string()),
                "Member must be between 4 and 12, inclusive",
            ),
            (
                "the MAC length both MAC operations carry",
                Some(t::VERIFY_MAC_INPUT_SCHEMA),
                "macLength",
                ViolationKind::MinValue("4".to_string()),
                "Member must be between 4 and 32, inclusive",
            ),
            (
                "the same member with no operation input in reach: the model answers",
                None,
                "macLength",
                ViolationKind::MinValue("4".to_string()),
                "Member must be between 4 and 32, inclusive",
            ),
            (
                "a member nested inside an attribute union",
                Some(t::GENERATE_PIN_DATA_INPUT_SCHEMA),
                "generationAttributes.visaPin.pinVerificationKeyIndex",
                ViolationKind::MaxValue("6".to_string()),
                "Member must be between 0 and 6, inclusive",
            ),
        ];
        for (case, input_schema, path, kind, expected) in rows {
            let actual = requirement(input_schema, path, &kind);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Every `@length` member states the interval the model declares at it, on either side
    /// of the window, at any depth, and whether or not the two bounds are the same number.
    ///
    /// Sources: the member shapes
    /// `smithy_query(query="shape",shape="EncryptedPinBlockType,HexLengthBetween2And4")`
    /// (16..32 and 2..4), `PrimaryAccountNumberType` (12..19), `InitializationVectorType`
    /// (16..32), `HexLengthEquals1` (1..1), `NumberLengthEquals2` (2..2), and each MAC
    /// operation's own `MessageData` — `MessageDataType` (2..8192) on `GenerateMac` and
    /// `CommandMessageDataType` (16..1024) on `GenerateMacEmvPinChange`, one member name
    /// the operation the request addressed is what tells apart.
    #[test]
    fn a_length_member_states_the_window_the_model_declares() {
        use crate::ops::types as t;
        // (case, the operation input in reach, the path the walk reports, the violation it
        // found, the requirement stated)
        let rows: Vec<(&str, Option<&Schema>, &str, ViolationKind, &str)> = vec![
            (
                "a value past the maximum",
                Some(t::VERIFY_PIN_DATA_INPUT_SCHEMA),
                "encryptedPinBlock",
                ViolationKind::MaxLength(32),
                "Member must have length between 16 and 32, inclusive",
            ),
            (
                "the same member below the minimum: the same window",
                Some(t::VERIFY_PIN_DATA_INPUT_SCHEMA),
                "encryptedPinBlock",
                ViolationKind::MinLength(16),
                "Member must have length between 16 and 32, inclusive",
            ),
            (
                "one member name two operations declare differently: this operation's",
                Some(t::GENERATE_MAC_INPUT_SCHEMA),
                "messageData",
                ViolationKind::MaxLength(8192),
                "Member must have length between 2 and 8192, inclusive",
            ),
            (
                "the same member name on the operation that bounds it tighter",
                Some(t::GENERATE_MAC_EMV_PIN_CHANGE_INPUT_SCHEMA),
                "messageData",
                ViolationKind::MinLength(16),
                "Member must have length between 16 and 1024, inclusive",
            ),
            (
                "a member nested inside an attribute union",
                Some(t::VERIFY_CARD_VALIDATION_DATA_INPUT_SCHEMA),
                "verificationAttributes.dynamicCardVerificationValue.\
                 applicationTransactionCounter",
                ViolationKind::MaxLength(4),
                "Member must have length between 2 and 4, inclusive",
            ),
            (
                "a member every data-encryption attribute set carries",
                Some(t::DECRYPT_DATA_INPUT_SCHEMA),
                "decryptionAttributes.symmetric.initializationVector",
                ViolationKind::MinLength(16),
                "Member must have length between 16 and 32, inclusive",
            ),
            (
                "the account number several operations carry",
                Some(t::VERIFY_CARD_VALIDATION_DATA_INPUT_SCHEMA),
                "primaryAccountNumber",
                ViolationKind::MinLength(12),
                "Member must have length between 12 and 19, inclusive",
            ),
            (
                "a member the model pins to one exact length",
                Some(t::GENERATE_PIN_DATA_INPUT_SCHEMA),
                "generationAttributes.ibm3624PinFromOffset.pinValidationDataPadCharacter",
                ViolationKind::MaxLength(1),
                "Member must have length between 1 and 1, inclusive",
            ),
            (
                "another exact length, nested two levels down",
                Some(t::GENERATE_AUTH_REQUEST_CRYPTOGRAM_INPUT_SCHEMA),
                "sessionKeyDerivationAttributes.mastercard.panSequenceNumber",
                ViolationKind::MaxLength(2),
                "Member must have length between 2 and 2, inclusive",
            ),
        ];
        for (case, input_schema, path, kind, expected) in rows {
            let actual = requirement(input_schema, path, &kind);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A `@length` clause states the length the check counted, and every other class states
    /// nothing of the value at all — including a value nothing at hand measures.
    #[test]
    fn a_length_clause_states_the_length_the_check_counted() {
        let at = |path: &str, kind: ViolationKind| Violation {
            path: path.to_string(),
            kind,
            value: None,
            sensitive: true,
        };
        // (case, the violation, how the value reaches the clause, what the clause names)
        let rows: Vec<(&str, Violation, SubmittedEcho, &str)> = vec![
            (
                "a value past the maximum, measured in characters",
                at("encryptedPinBlock", ViolationKind::MaxLength(32)),
                SubmittedEcho::Rendered("A".repeat(33)),
                "Value with length 33 ",
            ),
            (
                "a short value of the same member",
                at("encryptedPinBlock", ViolationKind::MinLength(16)),
                SubmittedEcho::Rendered("ABCD".to_string()),
                "Value with length 4 ",
            ),
            (
                "a length violation of a value nothing at hand measures",
                at("encryptedPinBlock", ViolationKind::MaxLength(32)),
                SubmittedEcho::Unrendered,
                "Value ",
            ),
            (
                "another constraint class on a value that WAS rendered",
                at("primaryAccountNumber", ViolationKind::Pattern("^[0-9]+$".to_string())),
                SubmittedEcho::Rendered("zzzz".to_string()),
                "Value ",
            ),
            (
                "an absent required member",
                at("encryptionAttributes", ViolationKind::MissingRequiredMember),
                SubmittedEcho::Absent,
                "Value ",
            ),
        ];
        for (case, violation, echo, expected) in rows {
            let actual = subject(&violation, &echo);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            let stated = clause(None, &violation, &echo);
            assert!(
                !stated.contains("A".repeat(33).as_str()) && !stated.contains("zzzz"),
                "case {case:?}: a clause states no submitted value, got {stated:?}"
            );
        }
    }

    /// Every bounded member of the shapes [`constrained_shapes`] lists is reachable under
    /// the shape it belongs to, with the window the model declares at it — and the member
    /// names this model declares with two DIFFERENT windows are the ones named below, which
    /// are the names [`declared_windows`] leaves out of its unqualified keys.
    ///
    /// This is what makes the window reachable for every bounded member of the model, and
    /// not only for the ones the rows above name: a model change that re-used a name with
    /// other bounds, or a shape whose schema this list spells wrongly, fails here instead
    /// of quietly degrading that member's clause to the one bound that failed.
    #[test]
    fn every_bounded_member_is_reachable_under_the_shape_it_belongs_to() {
        // (what is bounded, the windows collected for it, the member names this model
        // declares twice over with different bounds)
        let ambiguous = windows_of(
            "@range",
            &RANGE_WINDOWS,
            &RangeTrait::TRAIT_ID,
            |range: &RangeTrait| Some((range.min?, range.max?)),
        );
        assert!(
            ambiguous.is_empty(),
            "case \"@range\": this model declares no member name with two windows, got \
             {ambiguous:?}"
        );
        let ambiguous = windows_of(
            "@length",
            &LENGTH_WINDOWS,
            &LengthTrait::TRAIT_ID,
            |length: &LengthTrait| Some((length.min?, length.max?)),
        );
        assert_eq!(
            ambiguous,
            // `MessageData` is 2..8192 on the MAC operations and 16..1024 on the EMV PIN
            // change; `ApplicationTransactionCounter` and `UnpredictableNumber` are the
            // 2..4 and 2..8 hexadecimal members of the card data families and exactly 4 and
            // exactly 8 on the EMV derivations
            // (`smithy_query(query="shape",shape="DynamicCardVerificationCode,AmexAttributes")`).
            BTreeSet::from([
                "applicationTransactionCounter".to_string(),
                "messageData".to_string(),
                "unpredictableNumber".to_string(),
            ]),
            "case \"@length\": the member names this model declares with two windows"
        );
    }

    /// Assert that every member of [`constrained_shapes`] that declares a two-sided window
    /// at one constraint trait is reachable in `windows` under its own shape, with the
    /// window the model declares; answer the member names declared with two windows, which
    /// are the ones a path's leaf alone cannot tell apart.
    fn windows_of<T: 'static, B: Copy + PartialEq + std::fmt::Debug>(
        case: &str,
        windows: &HashMap<String, B>,
        id: &ShapeId,
        window: impl Fn(&T) -> Option<B>,
    ) -> BTreeSet<String> {
        let mut declared: HashMap<String, B> = HashMap::new();
        let mut ambiguous: BTreeSet<String> = BTreeSet::new();
        let mut counted = 0usize;
        for schema in constrained_shapes() {
            let shape = constraints::path::member(schema.shape_id().shape_name());
            for member in schema.members() {
                let (Some(name), Some(traits)) = (member.member_name(), member.traits()) else {
                    continue;
                };
                let Some(bounds) = constraint_trait::<T>(traits, id).and_then(&window) else {
                    continue;
                };
                let member_path = constraints::path::member(name);
                let key = format!("{shape}{PATH_STEP}{member_path}");
                assert_eq!(
                    windows.get(&key).copied(),
                    Some(bounds),
                    "case {case:?} {key:?}: expected the window the model declares at it, \
                     got {:?}",
                    windows.get(&key)
                );
                if declared
                    .insert(member_path.clone(), bounds)
                    .is_some_and(|already| already != bounds)
                {
                    ambiguous.insert(member_path);
                }
                counted += 1;
            }
        }
        assert!(
            counted > 0,
            "case {case:?}: the listed shapes declare such members, got none"
        );
        ambiguous
    }

    /// A member this model declares no window on, and a violation of another class, each
    /// state the sentence the validation framework words them with.
    #[test]
    fn every_other_class_states_the_frameworks_own_sentence() {
        use crate::ops::types as t;
        // (case, the operation input in reach, the path the walk reports, the violation)
        let rows: Vec<(&str, Option<&Schema>, &str, ViolationKind)> = vec![
            (
                "a member with no modelled range",
                Some(t::VERIFY_CARD_VALIDATION_DATA_INPUT_SCHEMA),
                "primaryAccountNumber",
                ViolationKind::MaxValue("19".to_string()),
            ),
            (
                "a member with no modelled length",
                Some(t::VERIFY_PIN_DATA_INPUT_SCHEMA),
                "pinDataLength",
                ViolationKind::MaxLength(12),
            ),
            (
                "a member name declared with two windows, with no operation input in reach",
                None,
                "messageData",
                ViolationKind::MaxLength(8192),
            ),
            (
                "an absent required member",
                Some(t::ENCRYPT_DATA_INPUT_SCHEMA),
                "encryptionAttributes",
                ViolationKind::MissingRequiredMember,
            ),
            (
                "a @pattern violation",
                Some(t::VERIFY_CARD_VALIDATION_DATA_INPUT_SCHEMA),
                "primaryAccountNumber",
                ViolationKind::Pattern("^[0-9]+$".to_string()),
            ),
        ];
        for (case, input_schema, path, kind) in rows {
            let shared = ::service_common::validation_message::requirement(kind.clone());
            let actual = requirement(input_schema, path, &kind);
            assert_eq!(
                actual, shared,
                "case {case:?}: expected the framework's sentence {shared:?}, got {actual:?}"
            );
        }
    }

    /// A member whose value fell outside the `@length` window the model declares at it, under
    /// an expression that admits no value of the size it was sent, is stated on that length
    /// alone — the `@pattern` violation the same value raises there is not a second error —
    /// while every other violation the walk collected is stated as it found it, whatever its
    /// class and whichever member it is about.
    ///
    /// The envelope counts the clauses that follow it, and the field list carries one entry
    /// per clause, so the suppression shows in all three of the count, the clauses and the
    /// entries.
    #[test]
    fn a_length_violation_is_the_only_thing_its_member_is_refused_on() {
        let at = |path: &str, kind: ViolationKind, echo: &str| {
            (
                Violation {
                    path: path.to_string(),
                    kind,
                    value: None,
                    sensitive: true,
                },
                SubmittedEcho::Rendered(echo.to_string()),
            )
        };
        // The expressions the model declares at the members below
        // (`smithy_query(query="shape",shape="InitializationVectorType,MessageDataType,\
        // EncryptedPinBlockType")`).
        let vector_pattern = "^(?:[0-9a-fA-F]{16}|[0-9a-fA-F]{32})$";
        let hex_pattern = "^(?:[0-9a-fA-F][0-9a-fA-F])+$";
        let block_pattern = "^[0-9a-fA-F]+$";
        let vector = "decryptionAttributes.symmetric.initializationVector";
        let short_vector = "0".repeat(15);
        let long_vector = "0".repeat(33);
        // One character past the window, and one character the expression does not admit.
        let unadmitted_block = format!("{}z", "0".repeat(32));
        // The same violation as the refusal SEAM is handed it: no request to re-read the
        // value from, the validating walk's own record of it carried on the violation, and no
        // `@sensitive` mark for the walk to have dropped it under.
        let seam = |path: &str, kind: ViolationKind, value: &str| {
            (
                Violation {
                    path: path.to_string(),
                    kind,
                    value: Some(value.to_string()),
                    sensitive: false,
                },
                SubmittedEcho::Unrendered,
            )
        };
        // (case, the violations the walk collected, the clauses the refusal states, each
        // under the pointer of the member it is about)
        type SuppressionRow<'a> = (
            &'a str,
            Vec<(Violation, SubmittedEcho)>,
            Vec<(&'a str, &'a str)>,
        );
        let rows: Vec<SuppressionRow<'_>> = vec![
            (
                "a value shorter than its window, which its expression cannot admit either",
                vec![
                    at(vector, ViolationKind::MinLength(16), &short_vector),
                    at(
                        vector,
                        ViolationKind::Pattern(vector_pattern.to_string()),
                        &short_vector,
                    ),
                ],
                vec![(
                    "/DecryptionAttributes/Symmetric/InitializationVector",
                    "Value with length 15 at \
                     '/DecryptionAttributes/Symmetric/InitializationVector' failed to satisfy \
                     constraint: Member must have length between 16 and 32, inclusive",
                )],
            ),
            (
                "the same member past the other bound of the window",
                vec![
                    at(vector, ViolationKind::MaxLength(32), &long_vector),
                    at(
                        vector,
                        ViolationKind::Pattern(vector_pattern.to_string()),
                        &long_vector,
                    ),
                ],
                vec![(
                    "/DecryptionAttributes/Symmetric/InitializationVector",
                    "Value with length 33 at \
                     '/DecryptionAttributes/Symmetric/InitializationVector' failed to satisfy \
                     constraint: Member must have length between 16 and 32, inclusive",
                )],
            ),
            (
                "a value INSIDE the window that its expression rejects: the pattern stands",
                vec![at(
                    "messageData",
                    ViolationKind::Pattern(hex_pattern.to_string()),
                    "zzzz",
                )],
                vec![(
                    "/MessageData",
                    "Value at '/MessageData' failed to satisfy constraint: Member must satisfy \
                     regular expression pattern: ^(?:[0-9a-fA-F][0-9a-fA-F])+$",
                )],
            ),
            (
                "one member's length violation leaves ANOTHER member's pattern violation stated",
                vec![
                    at("messageData", ViolationKind::MinLength(2), "z"),
                    at(
                        "messageData",
                        ViolationKind::Pattern(hex_pattern.to_string()),
                        "z",
                    ),
                    at(
                        "plainText",
                        ViolationKind::Pattern(hex_pattern.to_string()),
                        "zzz",
                    ),
                ],
                vec![
                    (
                        "/MessageData",
                        "Value with length 1 at '/MessageData' failed to satisfy constraint: \
                         Member must have length between 2 and 8192, inclusive",
                    ),
                    (
                        "/PlainText",
                        "Value at '/PlainText' failed to satisfy constraint: Member must satisfy \
                         regular expression pattern: ^(?:[0-9a-fA-F][0-9a-fA-F])+$",
                    ),
                ],
            ),
            (
                // `EncryptedPinBlockType` is 16..32 characters over an expression that
                // bounds no size at all (`^[0-9a-fA-F]+$`): an over-long value made of
                // characters it does not admit is at fault for both, and states both.
                "a value whose size the expression DOES admit keeps its pattern clause",
                vec![
                    at(
                        "encryptedPinBlock",
                        ViolationKind::MaxLength(32),
                        &unadmitted_block,
                    ),
                    at(
                        "encryptedPinBlock",
                        ViolationKind::Pattern(block_pattern.to_string()),
                        &unadmitted_block,
                    ),
                ],
                vec![
                    (
                        "/EncryptedPinBlock",
                        "Value with length 33 at '/EncryptedPinBlock' failed to satisfy \
                         constraint: Member must have length between 16 and 32, inclusive",
                    ),
                    (
                        "/EncryptedPinBlock",
                        "Value at '/EncryptedPinBlock' failed to satisfy constraint: Member must \
                         satisfy regular expression pattern: ^[0-9a-fA-F]+$",
                    ),
                ],
            ),
            (
                // The same pair as the refusal seam states it: the length the clause names
                // comes from the walk's own record of the value rather than from a request,
                // and the rule holds there too.
                "the same pair reached with no request beside it",
                vec![
                    seam(vector, ViolationKind::MinLength(16), &short_vector),
                    seam(
                        vector,
                        ViolationKind::Pattern(vector_pattern.to_string()),
                        &short_vector,
                    ),
                ],
                vec![(
                    "/DecryptionAttributes/Symmetric/InitializationVector",
                    "Value with length 15 at \
                     '/DecryptionAttributes/Symmetric/InitializationVector' failed to satisfy \
                     constraint: Member must have length between 16 and 32, inclusive",
                )],
            ),
            (
                "violations of every other class are stated as the walk found them",
                vec![
                    at(
                        "encryptionAttributes",
                        ViolationKind::MissingRequiredMember,
                        "",
                    ),
                    at("macLength", ViolationKind::MaxValue("32".to_string()), "99"),
                ],
                vec![
                    (
                        "/EncryptionAttributes",
                        "Value at '/EncryptionAttributes' failed to satisfy constraint: Member \
                         must not be null",
                    ),
                    (
                        "/MacLength",
                        "Value at '/MacLength' failed to satisfy constraint: Member must be \
                         between 4 and 32, inclusive",
                    ),
                ],
            ),
        ];
        for (case, violations, expected) in rows {
            let stated = boundary_exception(Some(crate::ops::types::GENERATE_MAC_INPUT_SCHEMA), &violations)
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got none"));
            let clauses: Vec<&str> = expected.iter().map(|(_, clause)| *clause).collect();
            let envelope = match clauses.len() {
                1 => format!("1 validation error detected. {}", clauses[0]),
                n => format!("{n} validation errors detected. {}", clauses.join("; ")),
            };
            assert_eq!(
                stated.message, envelope,
                "case {case:?}: expected {envelope:?}, got {:?}",
                stated.message
            );
            let fields: Vec<(String, String)> = stated
                .field_list
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|field| (field.path, field.message))
                .collect();
            let wanted: Vec<(String, String)> = expected
                .iter()
                .map(|(path, clause)| ((*path).to_string(), (*clause).to_string()))
                .collect();
            assert_eq!(
                fields, wanted,
                "case {case:?}: expected the field list {wanted:?}, got {fields:?}"
            );
        }
    }
}
