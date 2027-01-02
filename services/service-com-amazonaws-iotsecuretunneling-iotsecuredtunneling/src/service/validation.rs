// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a request the framework's boundary walk refused, and the
//! per-operation layer that is the only place able to word it in full.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused 400 `ValidationException`
//! before any handler runs, over AWS's envelope — `<N> validation error(s) detected: ` — with
//! one clause per violation naming the value that was rejected, the member path it sat at and
//! the requirement it failed. The envelope, the member paths and every requirement sentence
//! are the framework's and `service_common`'s; what this service states is only how the four
//! things below are RENDERED, each of them a property of a constraint CLASS rather than of any
//! one member or operation:
//!
//! 1. a `@pattern` requirement quotes the expression this service PUBLISHES for the member's
//!    shape: the character grammar without the `^`/`$` pair the model writes to make the match
//!    total, so a caller that lifts the expression out of the message and re-applies it
//!    locally gets what the service advertises — except for the expressions the AWS tagging
//!    surface publishes as declared, which are listed in [`PUBLISHED_AS_DECLARED`]
//!    (`service_common::validation::unanchored_unless_published_as_declared`, the tree's one
//!    renderer of that rule);
//! 2. an enumerated type's admissible values are LISTED in sorted order rather than in the
//!    order the model happens to declare them
//!    (`service_common::validation_message::in_sorted_enum_order`), so one enum reads the same
//!    way wherever it is carried;
//! 3. a constraint broken by one ELEMENT of a collection is stated at the COLLECTION MEMBER —
//!    no position and no `member` step — quoting the collection that member held and listing
//!    the element shape's WHOLE declared constraint set, so two offending elements of one
//!    collection are ONE validation error about one member; and a clause about the collection
//!    ITSELF (its own `@length`) quotes the collection the request carried, element for
//!    element, rather than the walk's `<n> items` summary of its size, which is not a value any
//!    caller sent;
//! 4. the clauses of one member run the member's own EXPRESSION first and its other
//!    requirements behind it
//!    (`service_common::validation_message::in_pattern_first_order`), the expression being the
//!    shape of the value and every other requirement a bound on it.
//!
//! Four request faults are not stated in that envelope at all, because a layer AHEAD of the
//! model's own constraints reports them in a sentence of its own: see [`stated_sentence`].
//!
//! Which constraints are ENFORCED is never decided here: every violation stated below comes
//! from the framework's own walk over the model's own traits, or — for the one expression that
//! walk declares and no engine in front of this service compiles — from the class
//! [`super::applied_expressions`] applies to the model's own trait.
//!
//! # Why a wrapper
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations alone and never the request they were found in, and two halves of rule 3
//! exist only in the request: the collection a clause quotes (the violation carries the one
//! offending element, or the walk's count summary) and the value of a member the walk elided.
//! [`StatedPerOperation`] is where they are — a per-operation wrapper, which holds the request
//! and can re-read it. A refusal that reaches `override_refusal` anyway is still worded by
//! [`refusal`] here, so the two paths cannot word one violation differently; it simply has no
//! collection to quote.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and the
//! request's own collections come from the tree's shared collecting walk
//! (`service_common::validation::refusing_violations_with_rendered_collections_over`, which
//! runs the protocol's own deserializer and the framework's own constraint walk and owns every
//! bound on what one clause may quote), the grouping, the element sets and the envelope are
//! `service_common::validation_message`'s, and the status and the wire envelope come from the
//! framework's own refusal channel.

use std::collections::HashMap;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::ProtocolError;
use service_common::submitted_collections::declaring_member;
use service_common::validation::{
    list_of_element, refusing_violations_with_rendered_collections_over,
    unanchored_unless_published_as_declared, PrintedStructures, SubmittedEcho,
};
use service_common::validation_message::{
    aws_validation_refusal_over_collections_stating_quoting, element_constraint_set,
    element_set_requirement, in_pattern_first_order, in_sorted_enum_order,
    quoting_the_submitted_collection, requirement,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Refused, Service, Violation,
    ViolationKind,
};

/// The shapes a member path of this service can name a member of: every operation INPUT, and
/// the one structure those inputs NEST that declares a collection of constrained scalars.
///
/// Why the nested shape is needed beside the inputs: codegen attaches a collection member's
/// element constraints to that member's OWN schema, which for a member of a nested structure
/// lives on THAT shape's schema rather than on the operation input's, and the set is looked up
/// by the member's own name ([`declaring_member`]).
///
/// ALL of them rather than the ones a recorded refusal happens to name: the rules this module
/// states hold for every constrained member of every operation. `grep -h
/// 'super::types::.*_INPUT_SCHEMA' src/ops/*.rs` names exactly the inputs, one per operation
/// file.
const DECLARING_SHAPES: &[&Schema] = {
    use crate::ops::types;

    &[
        types::CLOSE_TUNNEL_INPUT_SCHEMA,
        types::DESCRIBE_TUNNEL_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::LIST_TUNNELS_INPUT_SCHEMA,
        types::OPEN_TUNNEL_INPUT_SCHEMA,
        types::ROTATE_TUNNEL_ACCESS_TOKEN_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        // `DestinationConfig$services`, the one collection of constrained scalars this
        // model declares below an operation input
        // (`smithy_query(query="shape", shape="com.amazonaws.iotsecuretunneling#DestinationConfig")`).
        types::DESTINATION_CONFIG_SCHEMA,
    ]
};

/// The expressions this service publishes exactly as the MODEL declares them, whole-value
/// anchors included.
///
/// Which form a shape's expression is published in cannot be read off its text — every
/// `@pattern` of this model is spelled `^…$` — so it is reference data about the SHAPE, keyed
/// by the expression, and holds for every member targeting it. The tag grammar is not this
/// service's own: `TagKey` and `TagValue` target the one expression the AWS tagging surface
/// publishes, and that surface publishes it with the pair; this service's own shapes
/// (`TunnelId`, `NextToken`, `ThingName`, `Service`, `Description`) publish the character
/// grammar without it.
const PUBLISHED_AS_DECLARED: &[&str] = &[
    // `TagKey` and `TagValue` carry the one tag expression
    // (`smithy_query(query="shape", shape="com.amazonaws.iotsecuretunneling#TagKey")` and
    // `…#TagValue`, which declare the same text).
    r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$",
];

/// The `@pattern` expression a clause of this service quotes (rule 1).
fn quoted_pattern(pattern: &str) -> String {
    unanchored_unless_published_as_declared(pattern, PUBLISHED_AS_DECLARED)
}

/// How many member POSITIONS the collecting walk renders before it declines to quote a
/// collection at all.
///
/// A composite renders only once every one of its children was walked, so a list of `n`
/// elements of an `m`-member element needs about `n * (m + 1)` positions. The largest
/// collection this model declares is a tag collection of 200
/// (`smithy_query(query="shape", shape="com.amazonaws.iotsecuretunneling#TagList")`), whose
/// element is the two-member `Tag`, and a refusal about one is a refusal of a request that
/// went PAST that bound, so one element more: `(200 + 1) * (2 + 1)` = 603, rounded up to the
/// next power of two so the other members of the input carrying it — the destination
/// configuration and its own service list included — are walked as well. A request past that
/// is quoted nowhere and keeps the framework's own summary, which is the fail-safe direction.
const MAX_RENDERED_POSITIONS: usize = 1024;

/// This service's wording for the violations the framework's walk found, or `None` when there
/// is nothing to word.
///
/// `rendered` holds how the request's COLLECTION members render, keyed by the member path the
/// walk reports each at (`service_common::validation`'s collecting walk) — the value a clause
/// stated AT a collection member quotes, which no violation carries — together with the
/// request's own leaves where the one sentence that needs a sibling member asked for them
/// ([`reads_written_tag_values`]). An empty map is the honest answer of the one path that holds
/// no request ([`super::EmulatedService::override_refusal`]), and leaves such a clause stating
/// the member and the requirement alone.
pub(crate) fn refusal(
    violations: &[Violation],
    rendered: &HashMap<String, String>,
) -> Option<Refused> {
    if violations.is_empty() {
        return None;
    }
    // Rule 2, applied to every enumerated type of this model rather than to a table of them,
    // rule 4 over the clauses that result, and rule 3's value half over each of them.
    let sorted: Vec<Violation> = violations.iter().map(in_sorted_enum_order).collect();
    let stated: Vec<Violation> = in_pattern_first_order(&sorted)
        .into_iter()
        .map(|violation| quoting_the_collection(violation.clone(), rendered))
        .collect();
    if let Some(message) = stated_sentence(&stated, rendered) {
        return Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message,
        });
    }
    aws_validation_refusal_over_collections_stating_quoting(
        &Refusal::Invalid(stated),
        DECLARING_SHAPES,
        // Rule 1, for a clause about a member the walk REPORTED.
        quoted_pattern,
        |collection| rendered.get(collection).cloned(),
        stated_element_set,
        // A constraint broken by one of a MAP's values is not a refusal this model can earn:
        // it declares no map member at all, its tag collections being lists of a `Tag`
        // structure.
        |_| None,
    )
}

/// `violation` with the value half of its clause restored to the COLLECTION the request
/// carried, where the framework's walk stored its own summary of that collection's size
/// (`<n> items`, a value no caller sent).
///
/// The restoring rule is the shared one
/// ([`quoting_the_submitted_collection`], which touches only a clause whose stored value IS
/// that summary), over the rendering the collecting walk recorded for the very member the
/// clause is about — so a list of STRUCTURES is quoted too, element for element, and a
/// collection the walk declined to render keeps the framework's text.
fn quoting_the_collection(violation: Violation, rendered: &HashMap<String, String>) -> Violation {
    match rendered.get(&violation.path) {
        Some(collection) => {
            quoting_the_submitted_collection(violation, SubmittedEcho::Rendered(collection.clone()))
        }
        None => violation,
    }
}

/// The error code every constraint refusal of this service carries: the
/// `ValidationException` the framework's own refusal channel picks for this class on an
/// awsJson1_1 service, restated here because a chosen [`Refused`] replaces the code and the
/// message together.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The ONE sentence this service states INSTEAD of the model's constraint envelope, for the
/// four request faults it reports in words of its own, or `None` for every other refusal —
/// which is stated in that envelope.
///
/// All four are faults a layer AHEAD of the model's own constraints reports, so none of them
/// reaches the envelope — and a request carrying one is answered with that sentence ALONE,
/// whatever else it also broke, because that layer refuses it before the model's own walk is
/// reached at all: the destination configuration naming a thing this service cannot
/// address ([`crate::state::INVALID_THING_NAME_MESSAGE`]) or no service at all
/// ([`crate::state::SERVICES_REQUIRED_MESSAGE`]), and a tag collection that is empty
/// ([`crate::state::EMPTY_TAG_LIST_MESSAGE`]) or carries a half holding nothing but whitespace
/// — reported over the whole tag for a WRITE, which carries a value beside each key
/// ([`crate::state::whitespace_only_tags_message`]), and over the keys alone for a REMOVAL,
/// which carries only keys ([`crate::state::whitespace_only_tag_keys_message`]). The
/// destination is read in the order its own structure declares its members — the thing, then
/// the services it exposes — and before the tags the tunnel is to carry.
///
/// `rendered` is the collecting walk's renderings, which the WRITE's sentence reads the VALUE
/// of an offending tag out of: the key is what broke a modelled constraint, so the key is what
/// the violation carries.
fn stated_sentence(
    violations: &[Violation],
    rendered: &HashMap<String, String>,
) -> Option<String> {
    if violations.iter().any(names_no_addressable_thing) {
        return Some(crate::state::INVALID_THING_NAME_MESSAGE.to_string());
    }
    if violations.iter().any(names_no_destination_service) {
        return Some(crate::state::SERVICES_REQUIRED_MESSAGE.to_string());
    }
    if violations.iter().any(names_an_empty_tag_list) {
        return Some(crate::state::EMPTY_TAG_LIST_MESSAGE.to_string());
    }
    let tags = whitespace_only_written_tags(violations, rendered);
    if !tags.is_empty() {
        let pairs: Vec<(&str, &str)> = tags
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        return Some(crate::state::whitespace_only_tags_message(&pairs));
    }
    let keys = whitespace_only_removed_tag_keys(violations);
    (!keys.is_empty()).then(|| crate::state::whitespace_only_tag_keys_message(&keys))
}

/// The member path a tag collection of a write is reported at, as the validating walk spells
/// one. The tag-KEY list of a removal is a different member and a different rule: it admits
/// the empty list.
const TAGS: &str = "tags";

/// Whether `violation` is the one that says the request named a tag collection with nothing
/// in it — the `@length` minimum of the list the tag writes carry.
fn names_an_empty_tag_list(violation: &Violation) -> bool {
    violation.path == TAGS && matches!(violation.kind, ViolationKind::MinLength(_))
}

/// The member path `DestinationConfig$thingName` is reported at, as the validating walk
/// spells one.
const DESTINATION_THING_NAME: &str = "destinationConfig.thingName";

/// The member path `DestinationConfig$services` is reported at, as the validating walk
/// spells one.
const DESTINATION_SERVICES: &str = "destinationConfig.services";

/// Whether `violation` says the request's destination configuration names no thing this
/// service can address: a value outside ANY of the constraints `ThingName` declares, which
/// are one fact about the destination rather than three.
fn names_no_addressable_thing(violation: &Violation) -> bool {
    violation.path == DESTINATION_THING_NAME
}

/// Whether `violation` is the one that says the request's destination configuration names no
/// service: the `@required` member absent, or the list it carried empty (its `@length`
/// minimum).
fn names_no_destination_service(violation: &Violation) -> bool {
    violation.path == DESTINATION_SERVICES
        && matches!(
            violation.kind,
            ViolationKind::MissingRequiredMember | ViolationKind::MinLength(_)
        )
}

/// The whitespace-only tag keys a REMOVAL's violations report, in the order the walk found
/// them and each named once.
///
/// Read off the violations because the walk already reports every such key this layer can
/// see: the empty key breaks `TagKey`'s `@length` minimum, so it arrives here with the value
/// the request carried. A key of SPACES is inside the modelled grammar and so earns no
/// violation at all; that one is refused by the handler that would otherwise apply it
/// ([`crate::state::is_whitespace_only_tag_key`], the one reading of the rule).
fn whitespace_only_removed_tag_keys(violations: &[Violation]) -> Vec<&str> {
    let mut keys: Vec<&str> = Vec::new();
    for violation in violations {
        if list_of_element(&violation.path) != Some(TAG_KEYS) {
            continue;
        }
        let Some(key) = violation.value.as_deref() else {
            continue;
        };
        if crate::state::is_whitespace_only_tag_key(key) && !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// The whitespace-only tags a WRITE's violations report, each as the `(key, value)` pair the
/// refusal names, in the order the walk found them and each named once.
///
/// The same reading as [`whitespace_only_removed_tag_keys`] one member deeper, plus the half
/// no violation carries: the VALUE the request wrote beside the offending key, read from the
/// walk's rendering of that tag's own value position. A tag whose value the walk rendered
/// nothing for is reported with the empty value, which is what a tag carrying none holds. Two
/// tags are the same tag only when BOTH halves are, which is the rule the handler that refuses
/// the keys the model admits applies ([`crate::state::whitespace_only_tags`]).
fn whitespace_only_written_tags<'v>(
    violations: &'v [Violation],
    rendered: &HashMap<String, String>,
) -> Vec<(&'v str, String)> {
    let mut tags: Vec<(&'v str, String)> = Vec::new();
    for violation in violations {
        let Some(tag) = written_tag_of_key(&violation.path) else {
            continue;
        };
        let Some(key) = violation.value.as_deref() else {
            continue;
        };
        if !crate::state::is_whitespace_only_tag_key(key) {
            continue;
        }
        let value = rendered
            .get(&format!("{tag}.{TAG_VALUE_MEMBER}"))
            .cloned()
            .unwrap_or_default();
        if !tags
            .iter()
            .any(|(stated, held)| *stated == key && *held == value)
        {
            tags.push((key, value));
        }
    }
    tags
}

/// The member path of the tag ELEMENT whose `key` member `path` names, or `None` for a path
/// that names no written tag's key.
///
/// A write carries its tags as a list of `Tag` structures, so the walk reports a key at
/// `tags.<position>.member.key` and the tag it belongs to sits one member up.
fn written_tag_of_key(path: &str) -> Option<&str> {
    let tag = path.strip_suffix(&format!(".{TAG_KEY_MEMBER}"))?;
    (list_of_element(tag) == Some(TAGS)).then_some(tag)
}

/// Whether any of `violations` is a WRITE's whitespace-only tag key — the one refusal whose
/// sentence needs a member of the request no violation carries and no collection renders.
fn reads_written_tag_values(violations: &[Violation]) -> bool {
    violations.iter().any(|violation| {
        written_tag_of_key(&violation.path).is_some()
            && violation
                .value
                .as_deref()
                .is_some_and(crate::state::is_whitespace_only_tag_key)
    })
}

/// The member path the key list of a REMOVAL is reported at.
const TAG_KEYS: &str = "tagKeys";

/// The member a `Tag` structure carries its key under, as a path spells it.
const TAG_KEY_MEMBER: &str = "key";

/// The member a `Tag` structure carries its value under, as a path spells it.
const TAG_VALUE_MEMBER: &str = "value";

/// The requirement a clause stated at the collection member `collection` nests: the element
/// shape's WHOLE declared constraint set, inside `Member must satisfy constraint: [ … ]`, or
/// `None` where no shape of this model declares a constraint on that member's elements —
/// which leaves the clause the framework's own one about the element.
///
/// The set is read off the MODEL and not off the violations, which carry only the constraints
/// that FAILED: every element of one collection has to satisfy the same set, so the clause
/// advertises that whole set however many of its constraints one element broke. A member is
/// looked up by its OWN name, because a nested collection is declared by the structure that
/// holds it rather than by the operation's input.
fn stated_element_set(collection: &str) -> Option<String> {
    let declared = element_constraint_set(DECLARING_SHAPES, declaring_member(collection))?;
    let requirements: Vec<String> = declared.into_iter().map(stated_requirement).collect();
    Some(element_set_requirement(&requirements))
}

/// One constraint of an element shape as this service states that requirement: the
/// framework's own sentence over the two renderings this service chooses (rules 1 and 2), so
/// a requirement nested in a collection's clause and the same requirement on a member of its
/// own read alike.
fn stated_requirement(kind: ViolationKind) -> String {
    match sorted_value_set(kind) {
        ViolationKind::Pattern(pattern) => {
            requirement(ViolationKind::Pattern(quoted_pattern(&pattern)))
        }
        other => requirement(other),
    }
}

/// `kind` with an enumerated type's value set in the order this service lists one, reached
/// through the same shared order [`refusal`] applies to a reported violation, so a set nested
/// in a collection's clause and one stated at an enumerated member cannot be ordered
/// differently.
fn sorted_value_set(kind: ViolationKind) -> ViolationKind {
    in_sorted_enum_order(&Violation {
        path: String::new(),
        kind,
        value: None,
        sensitive: false,
    })
    .kind
}

/// One modelled operation, served so that a refused request is worded the way this service
/// words it, with the request's own collections in hand.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is the
/// one the generated routing table names for the same key, built from the SAME shared engine,
/// and a request this wrapper does not refuse is handed to it untouched — so the framework
/// still owns the whole deserialize -> validate -> handle -> serialize sequence and every
/// status, shape and message it answers with. This cannot refuse a request the framework's
/// own walk would accept, nor accept one it would refuse: the violations ARE that walk's.
///
/// The cost is DELIBERATE: a request's body is read twice, here and in the operation's own
/// sequence, because the framework hands no already-built input to an operation.
pub(crate) struct StatedPerOperation<Op> {
    operation: Op,
}

impl<Op> StatedPerOperation<Op> {
    /// Wrap one operation, already constructed from the shared engine.
    pub(crate) fn new(operation: Op) -> Self {
        Self { operation }
    }
}

impl<Op> ErasedOperation for StatedPerOperation<Op>
where
    Op: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across that await would
            // make this future non-`Send`.
            if let Some(refused) = stated_refusal::<Op>(svc, req) {
                return refused;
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

/// The refusal `req` earns from `Op`'s own modelled constraints, worded as this service words
/// one — or `None` for a request those constraints do not refuse at all, which is every
/// request the operation goes on to serve.
fn stated_refusal<Op: Operation>(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    // This model declares ONE protocol (`smithy_query(query="service_info")`: awsJson1_1), so
    // the definition's own codec is the one every request of this service is served in.
    let protocol = svc.definition().protocol();
    let (walked, mut rendered) = refusing_violations_with_rendered_collections_over::<Op>(
        protocol,
        req,
        MAX_RENDERED_POSITIONS,
        // A structure inside a quoted collection is stated over the members the request
        // CARRIED, which is the form a tag collection is quoted in.
        PrintedStructures::MembersSubmitted,
        ::service_common::validation::modelled_instant,
    );
    // A `@pattern` that walk DECLARES and cannot apply is still a requirement on the request,
    // so the values outside it are collected beside the walk's own violations and stated in the
    // same counted envelope ([`super::applied_expressions`], which decides which expression that
    // is and nothing about how it is worded).
    let violations = super::applied_expressions::stated_together(
        Op::INPUT_SCHEMA,
        walked,
        super::applied_expressions::violations_outside_the_applied_class::<Op>(protocol, req),
    );
    if reads_written_tag_values(&violations) {
        // The VALUE a write put beside an offending key is a SIBLING leaf of the member the
        // violation names, and the collecting walk above records collection positions only.
        // So the one sentence that names it reads the request's own leaves — a second read,
        // paid only by the refusal that states that sentence. A collection's rendering wins
        // where the two name one path, since that is the value a clause about a collection
        // quotes.
        for (path, value) in ::service_common::validation::submitted_request_leaves::<Op>(
            protocol, req,
        ) {
            rendered.entry(path).or_insert(value);
        }
    }
    let stated = refusal(&violations, &rendered)?;
    Some(svc.definition().refusal_response(
        ProtocolError::Invalid(violations),
        Some(stated),
        req,
    ))
}
