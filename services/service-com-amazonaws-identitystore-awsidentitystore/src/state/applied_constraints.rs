// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints this service applies ITSELF, where the request boundary
//! walks nothing.
//!
//! The boundary validator checks a request against the constraint traits codegen attaches
//! to the members of an operation's input, which leaves four kinds of constrained value
//! unchecked:
//!
//! * a `document` member, whose modelled type says nothing about the text it carries —
//!   `AttributeOperation$AttributeValue`, read through [`super::attribute_text`];
//! * a MAP KEY, which no codec writes as a constrained value, so no walk visits it —
//!   `CreateUserRequest$Extensions`, whose key targets `ExtensionName`;
//! * a member of a UNION, which this model constrains through the shape it targets —
//!   `MemberId$UserId`, which targets `ResourceId`;
//! * a member whose APPLIED expression is narrower than the trait the model snapshot
//!   carries — the ids this API resolves a resource by, whose ARN partition is the
//!   partition grammar and not the model's wildcard, and
//!   `NetworkConfiguration$ApiRestrictSourceVpcs`, whose entries are the ARNs of VPCs.
//!
//! Each is still constrained by this API, so each is checked here, before the request's
//! resolution: with the FRAMEWORK's own constraint walk, driven over a shadow member
//! schema carrying the modelled traits, so a constraint class the framework learns to
//! check cannot drift from the one the boundary applies — and worded by the same renderer
//! that words a refused modelled member ([`crate::service::validation`]), so one value set
//! is refused in one form of words wherever a request carries it.
//!
//! A FIFTH kind is checked here for the opposite reason: a member whose applied set is
//! WIDER than the model snapshot's — because the recorded service holds it to no maximum,
//! or because the character class it applies to free text is the class its own refusal
//! names, the snapshot's class together with the Unicode FORMAT category
//! ([`unwalked_violations`]). The walk applies a member's constraints as one set, so such a
//! member is kept out of the walk entirely (`skip_validation`) and its applied set is
//! checked here in the walk's place, stated in the walk's own words and message member.
//!
//! One check here is neither: the SEARCH stage of a listing, which holds a filter's value to
//! the narrower class the member's own shape declares after the boundary admitted it
//! ([`filter_class_violations`]) — a second stage of this service's own, naming the member
//! by the path the request forms rather than by the walk's spelling of it.
//!
//! NOTE on where this belongs: `services/common/src/unapplied_patterns.rs` is the shared
//! home for an expression the boundary DECLARES and does not apply as the service applies
//! it, which is what two of these are. They are not reached through that module here for a
//! reason of this service's own: a value past its member's `@length` is refused by the
//! walk before any per-operation seam reached from there runs, so the partition clause this
//! API states BESIDE that bound has to be found before the walk. Migrating them is a change
//! of its own, with that position added there — nothing here is to be inlined a second
//! time.

use ::std::collections::{BTreeMap, HashMap};
use ::std::sync::LazyLock;

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType, TraitMap};
use ::aws_smithy_schema_server::constraints::{
    validate, LengthTrait, PatternTrait, Violation, ViolationKind,
};
use ::aws_smithy_types::Document;

use crate::ops::types::MemberId;
use crate::service::refused_request::{self, RequestValues};
use crate::service::validation::{
    applied_message, constrained_part_message, ConstrainedPart, COLLECTION_STEP,
};
use ::service_common::validation::MAX_VIOLATIONS;

/// This service's Smithy namespace, for the shadow member schemas below.
const NAMESPACE: &str = "com.amazonaws.identitystore";

/// One shape's `@length` and `@pattern`, as the constraint walk reads them off a member.
pub(super) fn constraint_traits(
    length: (Option<i64>, Option<i64>),
    pattern: &'static str,
) -> TraitMap {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(LengthTrait::new(length.0, length.1)));
    traits.insert(Box::new(PatternTrait::new(pattern)));
    traits
}

/// The root of the shadow structure the constraint walk is driven over. Its member list is
/// empty on purpose: the walk visits what [`ShadowString`] WRITES, and a root struct schema
/// carries no member name so it contributes no path segment.
static SHADOW_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints",
        NAMESPACE,
        "AppliedConstraints",
    ),
    ShapeType::Structure,
    &[],
);

/// One value handed to the framework's constraint walk, written the way a codec writes a
/// string member so the walk runs the same checks the request boundary does for a modelled
/// string.
struct ShadowString<'a> {
    schema: &'static Schema,
    text: &'a str,
}

impl SerializableStruct for ShadowString<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(self.schema, self.text)
    }
}

/// Every constraint `schema` declares that `text` fails, reported at `path`.
///
/// `sensitive` is the model's answer for the member the value was sent in, not the shadow
/// schema's: a `@sensitive` member's value is withheld from the clause, as it is when the
/// boundary refuses the same value.
pub(super) fn string_violations(
    schema: &'static Schema,
    text: &str,
    path: &str,
    sensitive: bool,
) -> Vec<Violation> {
    validate(&ShadowString { schema, text }, &SHADOW_SCHEMA)
        .into_iter()
        .map(|violation| {
            let mut violation = violation;
            // The walk names the shadow member it was driven over; what the caller sent is
            // the member at `path`. The value stays as the walk recorded it — already
            // elided to the ceiling a message interpolates — unless the member is one the
            // model marks `@sensitive`, whose value no clause of this service states.
            violation.path = path.to_string();
            if sensitive {
                violation.value = None;
                violation.sensitive = true;
            }
            violation
        })
        .collect()
}

/// The `@length` of `ResourceId`: 1..100 characters
/// (`smithy_query(query="shape",shape="ResourceId")`).
const RESOURCE_ID_LENGTH: (Option<i64>, Option<i64>) = (Some(1), Some(100));

/// The `@pattern` of `ResourceId`: a bare resource id, with or without a directory
/// prefix, or the ARN of one (`smithy_query(query="shape",shape="ResourceId")`), the
/// model's text character for character.
const RESOURCE_ID_PATTERN: &str = r"^(arn:aws(-[a-z]{1,5}){0,3}:identitystore:::(user|group|membership)/)?([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$";

/// `ResourceId`'s modelled constraints.
static RESOURCE_ID_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(RESOURCE_ID_LENGTH, RESOURCE_ID_PATTERN));

/// A `ResourceId`-shaped value, as the constraint walk reads it.
static M_RESOURCE_ID: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$ResourceId",
        NAMESPACE,
        "ResourceId",
    ),
    ShapeType::String,
    "ResourceId",
    0,
)
.with_traits(&RESOURCE_ID_TRAITS);

/// The members whose id this service holds to the expression it APPLIES, before the
/// framework's walk: the member path a clause names, and the shape's constraints.
///
/// The model's ARN patterns spell the partition as a wildcard that admits any string of
/// lower-case letters after `aws`; what this API applies — and reports
/// (`crate::service::validation`) — is the partition GRAMMAR, so a value the wildcard
/// admits and the grammar does not is refused, and a value refused for its length states
/// the pattern clause beside it. Applied here rather than per handler because the walk
/// refuses an over-long value before any handler runs, and applied before the walk so the
/// value set this API admits is the one it reports.
///
/// Restated from the model by member NAME, the way every other table of this crate is: a
/// refusal carries a member path and no operation, and in this model each of these names
/// targets `ResourceId` wherever it appears. The LIST member `groupIds` is not here — its
/// elements are reported once at the list member with the whole constraint set its element
/// shape declares, which the walk's own fold produces — and neither is `memberId.userId`,
/// which the walk visits no value of at all (a union's member) and which
/// [`member_id_message`] holds to the same constraints inside the handler. The test
/// `tests/all/error_message_rules.rs` derives the model's `ResourceId` members and fails
/// when this and those two do not cover them.
pub const APPLIED_ID_MEMBERS: &[&str] = &["groupId", "membershipId", "userId"];

/// Every constraint of the members [`APPLIED_ID_MEMBERS`] names that the request being
/// served fails, in the order the walk met them.
fn applied_id_violations(request: &RequestValues) -> Vec<Violation> {
    APPLIED_ID_MEMBERS
        .iter()
        .filter_map(|member| Some((member, request.text(member)?)))
        .flat_map(|(member, value)| string_violations(&M_RESOURCE_ID, value, member, false))
        .collect()
}

/// Why the `MemberId` at `path` is not a member this API can name, or `None` when it is
/// one.
///
/// The modelled union declares one variant, `UserId`, whose target is `ResourceId`
/// (`smithy_query(query="shape",shape="MemberId")`) — so the id a request names a member
/// by carries that shape's `@length` and `@pattern`, and a value outside them is a bad
/// REQUEST rather than a member that is missing. Asked before any lookup, so no store is
/// resolved for an id no user could ever have.
pub fn member_id_message(member_id: &MemberId, path: &str) -> Option<String> {
    let MemberId::UserId(user_id) = member_id;
    applied_message(&string_violations(
        &M_RESOURCE_ID,
        user_id,
        &format!("{path}.userId"),
        false,
    ))
}

/// Every constraint this service applies ITSELF to the request being served, before the
/// framework's walk runs: the id members whose applied expression is narrower than the
/// model's trait ([`APPLIED_ID_MEMBERS`]) and the listing filter values the SEARCH stage
/// holds to the narrower class the member's own shape declares
/// ([`filter_class_violations`]).
///
/// Held to [`MAX_VIOLATIONS`], the ceiling the framework's own walk collects under and the
/// most clauses one refusal of this service states, so neither the work this check does
/// nor the length of the message it produces is sized by the request.
///
/// Empty when the request satisfies them, which is when the framework's own walk decides
/// the request — this check never admits anything the walk would refuse, it only refuses
/// what the walk would refuse in other words or cannot see at all.
pub fn applied_violations(request: &RequestValues) -> Vec<Violation> {
    let mut violations = applied_id_violations(request);
    violations.extend(filter_class_violations(request));
    violations.truncate(MAX_VIOLATIONS);
    violations
}

/// The character class the two interchangeable sensitive TEXT shapes of this model declare —
/// `SensitiveStringType` and `GroupDisplayName`
/// (`smithy_query(query="shape",shape="SensitiveStringType,GroupDisplayName")`): letters,
/// marks, symbols, numbers, punctuation, tab, newline, carriage return and the three space
/// characters the model spells out literally (U+0020, U+00A0, U+3000) — the model's text
/// character for character, with the two spaces outside ASCII written as `\u{..}` escapes
/// the compiler turns back into those characters.
const MODEL_TEXT_PATTERN: &str = "^[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\t\\n\\r \u{a0}\u{3000}]+$";

/// The character class this API APPLIES to that text: the class above together with the
/// Unicode FORMAT category.
///
/// It is the class this API's own refusal NAMES for such a member, and a service applies the
/// class it names: a value whose only out-of-class characters are format characters — a
/// zero-width joiner in an emoji sequence, a soft hyphen, the joiners Indic and Arabic text
/// are written with — is admitted, and the text it is part of is stored and read back
/// character for character.
const WIDENED_TEXT_PATTERN: &str =
    "^[\\p{L}\\p{M}\\p{S}\\p{N}\\p{P}\\p{Cf}\\t\\n\\r \u{a0}\u{3000}]+$";

/// The `@length` the two sensitive text shapes declare: 1..1024 characters
/// (`smithy_query(query="shape",shape="SensitiveStringType,GroupDisplayName")`).
const STORED_TEXT_LENGTH: (Option<i64>, Option<i64>) = (Some(1), Some(1024));

/// The set this API applies to the free TEXT of a user or a group: those bounds and the
/// class it names.
static STORED_TEXT_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(STORED_TEXT_LENGTH, WIDENED_TEXT_PATTERN));

/// The class alone, for the one question the SEARCH stage asks of the stage outside it:
/// would the request boundary refuse this value's CHARACTERS?
static WIDENED_TEXT_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits((None, None), WIDENED_TEXT_PATTERN));

/// A member holding the free text of a user or a group, as the constraint walk reads it.
static M_STORED_TEXT: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$StoredText",
        NAMESPACE,
        "StoredText",
    ),
    ShapeType::String,
    "StoredText",
    3,
)
.with_traits(&STORED_TEXT_TRAITS);

/// The same value read against the applied CLASS alone, for the one question the search
/// stage asks of the stage outside it: would the boundary refuse this value?
static M_WIDENED_TEXT: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$WidenedText",
        NAMESPACE,
        "WidenedText",
    ),
    ShapeType::String,
    "WidenedText",
    4,
)
.with_traits(&WIDENED_TEXT_TRAITS);

/// Every listing FILTER value of the request being served that this service's SEARCH stage
/// refuses: a value the request boundary admitted — its characters are the class this API
/// applies there, the format category included — whose out-of-class characters the class
/// the member's own shape declares does not admit.
///
/// A filter's value is MATCHED against records rather than stored, and a second, service-side
/// check holds it to that narrower class. The stage is this service's own rather than the
/// boundary's, so it names the offending member by the path the REQUEST forms — the list
/// member, the element's 1-based position and the member's name ([`service_stage_path`]) —
/// where the boundary's refusal of the same member keeps the step its walk writes for the
/// step into an element.
///
/// A value whose characters the BOUNDARY refuses is left to the boundary
/// ([`unwalked_violations`] applies the class there), so a value is refused once, by the
/// stage whose class it is outside, and the clause quotes that stage's class.
///
/// The member targets a `@sensitive` shape, so each violation is recorded as one whose
/// value is WITHHELD: the clause names the member and the constraint it failed, and never
/// echoes what was sent.
fn filter_class_violations(request: &RequestValues) -> Vec<Violation> {
    request
        // How many filters a request carries is the CALLER's, so the values evaluated — and
        // with them the clauses a message can carry — are held to the ceiling one refusal
        // states clauses under.
        .member_texts(&[ATTRIBUTE_VALUE_MEMBER], MAX_VIOLATIONS)
        .into_iter()
        .filter(|(path, _)| is_filter_value(path))
        .filter(|(path, value)| string_violations(&M_WIDENED_TEXT, value, path, true).is_empty())
        .flat_map(|(path, value)| {
            string_violations(
                &M_FILTER_TEXT_CLASS,
                value,
                &service_stage_path(&path),
                true,
            )
        })
        .collect()
}

/// The member path a check of this service's OWN names a value by, where that value sits
/// inside a collection: the list member, the element's 1-based position and the member's
/// own name.
///
/// Without the step the validating WALK writes for the step from a collection into one of
/// its elements (`crate::service::validation::COLLECTION_STEP`): that segment is the walk's
/// spelling of the path, which the boundary's own refusal of the very same member keeps, and
/// a stage that is not the walk does not borrow it.
fn service_stage_path(path: &str) -> String {
    path.split('.')
        .filter(|segment| *segment != COLLECTION_STEP)
        .collect::<Vec<&str>>()
        .join(".")
}

/// Every text member of the request being served that holds free text of a user or a group
/// and fails the set this API applies to such text: the member's modelled bounds and the
/// character class this API names ([`WIDENED_TEXT_PATTERN`]).
///
/// The walk is not driven over these members (`skip_validation` on the structures that
/// declare them, in `crate::ops::types`), because the class this API applies to them is
/// WIDER than the one the model snapshot carries, and the walk applies a member's
/// constraints as one set. Everything else about such a refusal is the walk's: the member
/// path, the clause, the expression the clause quotes and the message member it is stated
/// in. The members are the ones whose target is one of this model's two sensitive text
/// shapes (`crate::service::validation::ATTRIBUTE_TEXT_MEMBERS`), wherever in the request
/// they sit.
///
/// Two kinds of value that NAME one of those members are not such text: a listing filter's
/// value, which is matched rather than stored and keeps its own stages
/// ([`filter_class_violations`], [`unwalked_violations`]), and anything a `document` member
/// carries ([`inside_document`]).
///
/// Every one of them targets a `@sensitive` shape, so each violation is recorded as one
/// whose value is WITHHELD: the clause names the member and the constraint it failed, and
/// never echoes what was sent.
fn stored_text_violations(request: &RequestValues) -> Vec<Violation> {
    request
        // How many such members a request carries is the CALLER's, so the values evaluated —
        // and with them the clauses a message can carry — are held to the ceiling one
        // refusal states clauses under.
        .member_texts(
            crate::service::validation::ATTRIBUTE_TEXT_MEMBERS,
            MAX_VIOLATIONS,
        )
        .into_iter()
        .filter(|(path, _)| !inside_document(path) && !is_filter_value(path))
        .flat_map(|(path, value)| string_violations(&M_STORED_TEXT, value, &path, true))
        .collect()
}

/// The modelled text class with NO maximum: the class a FILTER's value is held to by the
/// search stage.
///
/// A filter's value is searched for rather than stored, so the one thing its length decides
/// is how many records hold it — none, past any length a record's own attribute can reach.
/// The class still holds: the records searched hold only the characters the member's own
/// shape admits, so the search refuses a value outside that class and states it
/// ([`filter_class_violations`]).
static M_FILTER_TEXT_CLASS: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$FilterText",
        NAMESPACE,
        "FilterText",
    ),
    ShapeType::String,
    "FilterText",
    5,
)
.with_traits(&FILTER_TEXT_CLASS_TRAITS);

/// The filter-value class's constraints: the member's own `@pattern` and no bound.
static FILTER_TEXT_CLASS_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits((None, None), MODEL_TEXT_PATTERN));

/// The member name this model gives BOTH a text-valued member and two `document` ones:
/// `Filter$AttributeValue` is the sensitive text shape, while
/// `AttributeOperation$AttributeValue` and `UniqueAttribute$AttributeValue` are `document`
/// (`smithy_query(query="shape",shape="Filter,AttributeOperation,UniqueAttribute")`).
const ATTRIBUTE_VALUE_MEMBER: &str = "attributeValue";

/// The list member whose elements carry a FILTER, the one `attributeValue` of this model
/// that is text, as a member path's first segment.
const FILTERS_MEMBER_PREFIX: &str = "filters.";

/// The map member whose VALUES are `document`s — the extension data an extension name
/// carries (`smithy_query(query="shape",shape="Extensions")`) — as a member path's first
/// segment.
const EXTENSIONS_MEMBER_PREFIX: &str = "extensions.";

/// Whether the value at `path` is one a `document` member CARRIES: that member itself, or
/// anything nested inside it.
///
/// A `document` declares no class and no length of its own, and the member names inside one
/// are the caller's own JSON rather than members of this model. WHICH member's value a
/// document is is named by the request itself — an `AttributeOperation`'s `attributePath`, a
/// `UniqueAttribute`'s — so the constraints of the member being written are applied where
/// that value is read ([`super::attribute_text`], which holds an attribute to the same set
/// under the attribute's own name) and not here, where a clause could only name a position
/// in a list; and extension data is constrained by nothing but its key
/// ([`extension_keys_message`]).
fn inside_document(path: &str) -> bool {
    if is_filter_value(path) {
        return false;
    }
    path.starts_with(EXTENSIONS_MEMBER_PREFIX)
        || path.split('.').any(|segment| segment == ATTRIBUTE_VALUE_MEMBER)
}

/// Whether the member at `path` carries a listing FILTER's value — the one
/// `attributeValue` of this model that is text.
fn is_filter_value(path: &str) -> bool {
    path.rsplit('.').next() == Some(ATTRIBUTE_VALUE_MEMBER)
        && path.starts_with(FILTERS_MEMBER_PREFIX)
}

/// The `@length` this API APPLIES to a member whose modelled maximum it does not hold a
/// value to: the minimum its shape declares, and no maximum.
///
/// The members are the ones a request is MATCHED by rather than stores — an external
/// identifier a resource is resolved by, a listing filter's value — and for each of them the
/// recorded service takes a value past the modelled maximum as the value it is: a resolution
/// answers the resource class it matches none of, and a listing answers the records that
/// hold it, which are none. The minimum stays the model's: a member has to carry a value to
/// be matched by at all.
const MATCHED_VALUE_LENGTH: (Option<i64>, Option<i64>) = (Some(1), None);

/// The `@pattern` of `ExternalIdIssuer` and `ExternalIdIdentifier`, the shapes an external
/// identifier's two members target (`smithy_query(query="shape",shape="ExternalId")`), the
/// model's text character for character.
const EXTERNAL_ID_PATTERN: &str = r"^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$";

/// The set an external identifier's members are held to.
static EXTERNAL_ID_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(MATCHED_VALUE_LENGTH, EXTERNAL_ID_PATTERN));

/// An external identifier's value, as the constraint walk reads it.
static M_EXTERNAL_ID: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$ExternalId",
        NAMESPACE,
        "ExternalId",
    ),
    ShapeType::String,
    "ExternalId",
    6,
)
.with_traits(&EXTERNAL_ID_TRAITS);

/// The members an EXTERNAL IDENTIFIER arrives in: an issuer and the id it issued
/// (`smithy_query(query="shape",shape="ExternalId")`). By member NAME, like every other
/// table of this crate: a refusal carries a member path and no operation, and in this model
/// each of these names targets one of those two shapes wherever it appears — which in a
/// REQUEST is inside the `AlternateIdentifier` union alone, every other use of the structure
/// being a response member.
const EXTERNAL_ID_MEMBERS: &[&str] = &["id", "issuer"];

/// The set a listing filter's value is held to at the BOUNDARY: the same bounds, and the
/// class this API applies to this model's text ([`WIDENED_TEXT_PATTERN`]) — the narrower
/// class the member's own shape declares is the SEARCH stage's own clause, stated by
/// [`filter_class_violations`], so the two stages keep wording the same value the same way
/// they did when the walk applied the member's bounds.
static FILTER_VALUE_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(MATCHED_VALUE_LENGTH, WIDENED_TEXT_PATTERN));

/// A filter's value, as the constraint walk reads it.
static M_FILTER_VALUE: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$FilterValue",
        NAMESPACE,
        "FilterValue",
    ),
    ShapeType::String,
    "FilterValue",
    7,
)
.with_traits(&FILTER_VALUE_TRAITS);

/// Every constraint of the members the boundary walk is NOT driven over that the request
/// being served fails.
///
/// The walk applies a member's constraints as ONE set, so a member whose APPLIED set differs
/// from the modelled one is kept out of it (`skip_validation` on the structure that declares
/// it, in `crate::ops::types`) and the applied set is checked here instead. Everything about
/// such a refusal is the walk's: the member path, the clause, the expression the clause
/// quotes and the message member it is stated in — only the set differs, and only by the
/// maximum this API does not hold these values to ([`MATCHED_VALUE_LENGTH`]).
///
/// Held to [`MAX_VIOLATIONS`] for the same reason the walk's own collection is: neither the
/// work nor the message is sized by the request.
pub fn unwalked_violations(request: &RequestValues) -> Vec<Violation> {
    let mut violations: Vec<Violation> = request
        .member_texts(EXTERNAL_ID_MEMBERS, MAX_VIOLATIONS)
        .into_iter()
        .flat_map(|(path, value)| string_violations(&M_EXTERNAL_ID, value, &path, true))
        .collect();
    violations.extend(stored_text_violations(request));
    violations.extend(
        request
            .member_texts(&[ATTRIBUTE_VALUE_MEMBER], MAX_VIOLATIONS)
            .into_iter()
            .filter(|(path, _)| is_filter_value(path))
            .flat_map(|(path, value)| string_violations(&M_FILTER_VALUE, value, &path, true)),
    );
    violations.truncate(MAX_VIOLATIONS);
    violations
}

/// The `@length` of `VpcArn`: 12..128 characters
/// (`smithy_query(query="shape",shape="VpcArn")`).
const VPC_ARN_LENGTH: (Option<i64>, Option<i64>) = (Some(12), Some(128));

/// The expression an entry of `NetworkConfiguration$ApiRestrictSourceVpcs` is APPLIED:
/// the `VpcArn` pattern with its ARN prefix REQUIRED rather than optional, because the
/// member holds "a list of virtual private cloud (VPC) ARNs"
/// (`smithy_query(query="doc",shape="NetworkConfiguration",member="ApiRestrictSourceVpcs")`)
/// and a bare VPC id is no ARN. Everything else is the model's text character for
/// character, anchors included, so the expression reported to the caller is the one
/// applied ([`crate::service::validation`] drops the anchors as it reports it).
const VPC_ARN_PATTERN: &str = r"^arn:aws(-[a-z]{1,5}){0,3}:ec2:[a-z]{2,4}(-[a-z]{1,10}){1,3}-[0-9]{1,2}:[0-9]{12}:vpc/vpc-([0-9a-f]){8}(([0-9a-f]){9})?$";

/// The applied `VpcArn` constraints.
static VPC_ARN_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(VPC_ARN_LENGTH, VPC_ARN_PATTERN));

/// A VPC ARN, as the constraint walk reads it.
static M_VPC_ARN: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$VpcArn",
        NAMESPACE,
        "VpcArn",
    ),
    ShapeType::String,
    "VpcArn",
    1,
)
.with_traits(&VPC_ARN_TRAITS);

/// Why the VPC ARNs at `member` are not values this API stores, or `None` when every one
/// of them is.
///
/// The clause is the one a collection member carries: the constraint SET its elements
/// must satisfy, over the member's value as the caller sent it — so a caller sees which
/// list was refused and what its entries have to be, rather than which position happened
/// to hold a bad one.
pub fn vpc_arns_message(entries: &[String], member: &str) -> Option<String> {
    let offending = entries
        .iter()
        .any(|entry| !string_violations(&M_VPC_ARN, entry, member, false).is_empty());
    offending.then(|| {
        constrained_part_message(
            member,
            &rendered_list(entries),
            ConstrainedPart::Elements,
            &element_constraint_set(VPC_ARN_LENGTH, VPC_ARN_PATTERN),
        )
    })
}

/// The `@length` of `ExtensionName`: 1..50 characters
/// (`smithy_query(query="shape",shape="ExtensionName")`).
const EXTENSION_NAME_LENGTH: (Option<i64>, Option<i64>) = (Some(1), Some(50));

/// The `@pattern` of `ExtensionName`, the shape an `Extensions` key targets
/// (`smithy_query(query="shape",shape="Extensions,ExtensionName")`), the model's text
/// character for character.
const EXTENSION_NAME_PATTERN: &str = r"^aws:identitystore:[a-z]{1,20}$";

/// `ExtensionName`'s modelled constraints.
static EXTENSION_NAME_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| constraint_traits(EXTENSION_NAME_LENGTH, EXTENSION_NAME_PATTERN));

/// An extension name, as the constraint walk reads it.
static M_EXTENSION_NAME: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.identitystore#AppliedConstraints$ExtensionName",
        NAMESPACE,
        "ExtensionName",
    ),
    ShapeType::String,
    "ExtensionName",
    2,
)
.with_traits(&EXTENSION_NAME_TRAITS);

/// Why the keys of the extension map at `member` are not names this API stores, or `None`
/// when every one of them is.
///
/// A map's keys are constrained through the map SHAPE, and no codec writes a key as a
/// value of its own, so the boundary walk never visits one: the check is this service's.
/// The clause states the constraint set the KEYS must satisfy, over the map as the caller
/// sent it.
pub fn extension_keys_message(
    extensions: &HashMap<String, Document>,
    member: &str,
) -> Option<String> {
    let offending = extensions
        .keys()
        .any(|key| !string_violations(&M_EXTENSION_NAME, key, member, false).is_empty());
    offending.then(|| {
        constrained_part_message(
            member,
            &rendered_map(extensions),
            ConstrainedPart::MapKeys,
            // A key is not an element of a collection, so no "must not be null" closes
            // the set: a map carries no null key to refuse.
            &[
                ViolationKind::MaxLength(EXTENSION_NAME_LENGTH.1.unwrap_or_default()),
                ViolationKind::MinLength(EXTENSION_NAME_LENGTH.0.unwrap_or_default()),
                ViolationKind::Pattern(EXTENSION_NAME_PATTERN.to_string()),
            ],
        )
    })
}

/// The constraint set the ELEMENTS of a collection member must satisfy, in the order a
/// service states it: the length maximum, the length minimum, the pattern, and last that
/// an element must not be null — which every element shape requires and no trait records.
fn element_constraint_set(
    length: (Option<i64>, Option<i64>),
    pattern: &'static str,
) -> Vec<ViolationKind> {
    let mut set = Vec::new();
    if let Some(max) = length.1 {
        set.push(ViolationKind::MaxLength(max));
    }
    if let Some(min) = length.0 {
        set.push(ViolationKind::MinLength(min));
    }
    set.push(ViolationKind::Pattern(pattern.to_string()));
    set.push(ViolationKind::MissingRequiredMember);
    set
}

/// A list member's value as a refusal quotes it: its entries, in the order the request
/// sent them, bracketed and comma-separated — each elided, and the whole stopped, on the
/// ceilings a clause states a value within
/// ([`crate::service::refused_request::elided_value`]).
fn rendered_list(entries: &[String]) -> String {
    let mut rendered = String::from("[");
    for (index, entry) in entries.iter().enumerate() {
        if rendered.len() >= refused_request::MAX_RENDERED_COLLECTION {
            return format!("{rendered}... [{} entries]", entries.len());
        }
        if index > 0 {
            rendered.push_str(", ");
        }
        rendered.push_str(&refused_request::elided_value(entry));
    }
    rendered.push(']');
    rendered
}

/// A map member's value as a refusal quotes it: `{<key>=<value>, …}`, its entries ordered
/// by key so one request is quoted one way however the map was built, on the same
/// ceilings.
fn rendered_map(entries: &HashMap<String, Document>) -> String {
    let ordered: BTreeMap<&String, &Document> = entries.iter().collect();
    let mut rendered = String::from("{");
    for (index, (key, value)) in ordered.into_iter().enumerate() {
        if rendered.len() >= refused_request::MAX_RENDERED_COLLECTION {
            return format!("{rendered}... [{} entries]", entries.len());
        }
        if index > 0 {
            rendered.push_str(", ");
        }
        rendered.push_str(key);
        rendered.push('=');
        rendered.push_str(&rendered_document(value, 0));
    }
    rendered.push('}');
    rendered
}

/// A `document` value as a refusal quotes it: its JSON contents without the quoting a
/// JSON text puts around a string or a member name, which is how this API's refusals
/// render the extension data a key carried.
///
/// A caller chooses both the size and the NESTING of a document, so both are bounded: a
/// value is elided past the ceiling a clause states one within, and a structure deeper
/// than [`crate::service::refused_request::MAX_RENDERED_DEPTH`] renders as that elision
/// alone rather than as another frame of recursion.
fn rendered_document(value: &Document, depth: usize) -> String {
    let rendered = match value {
        Document::Number(number) => match number {
            ::aws_smithy_types::Number::PosInt(value) => value.to_string(),
            ::aws_smithy_types::Number::NegInt(value) => value.to_string(),
            ::aws_smithy_types::Number::Float(value) => value.to_string(),
        },
        Document::String(text) => text.clone(),
        Document::Bool(value) => value.to_string(),
        Document::Null => "null".to_string(),
        _ if depth >= refused_request::MAX_RENDERED_DEPTH => {
            refused_request::ELIDED.to_string()
        }
        Document::Object(members) => {
            let ordered: BTreeMap<&String, &Document> = members.iter().collect();
            let members: Vec<String> = ordered
                .into_iter()
                .map(|(key, value)| format!("{key}={}", rendered_document(value, depth + 1)))
                .collect();
            format!("{{{}}}", members.join(", "))
        }
        Document::Array(entries) => {
            let entries: Vec<String> = entries
                .iter()
                .map(|entry| rendered_document(entry, depth + 1))
                .collect();
            format!("[{}]", entries.join(", "))
        }
    };
    refused_request::elided_value(&rendered)
}
