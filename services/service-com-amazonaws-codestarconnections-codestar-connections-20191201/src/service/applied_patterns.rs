// SPDX-License-Identifier: CC0-1.0

//! The modelled expression this service's request validator holds a member to over the WHOLE
//! value, applied before any handler of this service runs — and the clause such a refusal
//! states about a COLLECTION's elements.
//!
//! # The rules
//!
//! * A member's `@pattern` is a requirement about the REQUEST: a value the expression does not
//!   admit is refused as invalid input, naming that member and quoting the expression, before
//!   any state this service holds is looked at — so a malformed value never reaches the tag
//!   store and nothing the request asks for is applied.
//!
//!   The framework's constraint walk applies such an expression the way Smithy specifies one,
//!   a FIND: the expression has to match SOMEWHERE in the value
//!   (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here). The validator in
//!   front of this service MATCHES the whole value instead, with a `.` matching no line
//!   terminator, so a value carrying one does not satisfy the open expression this model gives
//!   a member it otherwise constrains by length alone ([`OPEN_EXPRESSION`]) — while the
//!   framework's search finds that expression's empty match in every string at all, so such a
//!   value was admitted here and refused there.
//!
//! * A constraint broken by one of a collection's ELEMENTS is reported by the framework once
//!   per offending element, at `<collection>.<position>.member`, naming only the constraint
//!   that element broke. AWS states ONE clause at the COLLECTION MEMBER instead: it quotes the
//!   whole collection the request carried and nests every requirement the ELEMENT shape
//!   declares inside `Member must satisfy constraint: [ … ]`. So one collection whose elements
//!   are at fault is ONE validation error about one member, however many of its elements broke
//!   however many of its requirements.
//!
//! # Where the rules live
//!
//! In the tree's one home for each: `::service_common::unapplied_patterns`, whose
//! [`violations_outside_the_applied_class`] is the entry point for a validator holding a member
//! to a class the model does not publish, and `::service_common::validation_message`, whose
//! grouped entry point states a collection's clause. What is stated HERE is only what is this
//! service's own: WHICH class that validator applies to WHICH declared expression
//! ([`applied_class`], as that seam takes it — a predicate over the value, keyed by the
//! expression the MODEL declares, so no member and no operation is named and a model refresh
//! needs no edit; the class is stated per service, and not shared, because WHICH class a
//! validator applies is a fact about that service rather than about the expression), and the
//! words a clause of this service carries, which are
//! [`super::validation`]'s — the one place every constraint refusal of this service is worded,
//! so a clause about one member reads the same whichever walk found it. The element set a
//! grouped clause nests is read off the input schema of the operation that was CALLED, so it
//! is the model's own and is never written here either.
//!
//! # Why a per-operation layer
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so neither rule can be applied there: the expression has to be
//! applied to the REQUEST, against the input schema of the operation the request named, and
//! the collection a grouped clause quotes is the value a member HELD, which no violation
//! carries. A per-operation layer has both, which is why this is one.
//!
//! WHICH operations are served through it: the ones whose input can carry such a clause —
//! every operation whose input declares the open expression, at a member of its own, at the
//! elements of a collection it holds, or at a member of the tag structure its body nests
//! ([`applying_the_open_expression`]). Every other operation resolves through the table
//! behind this one and reads its body no extra time. A request this layer has nothing to say
//! about is handed to the operation behind it untouched, so every status, shape and message
//! this service answers otherwise is unchanged.

use std::collections::HashMap;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::unapplied_patterns::{
    stated_together, violations_outside_the_applied_class, AdmittedValues, NestedBodyShapes,
};
use ::service_common::validation::{
    list_of_element, refusing_violations_with_lists, submitted_request_rendered_lists,
};
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_quoting_withholding_violations_stating_clauses as stated_over_elements,
    declares_map_member, element_constraint_set,
};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, ServerHttpProtocol, Service,
    Violation,
};

/// The expression this model gives a member whose characters it does not constrain at all —
/// a tag's key and value (`smithy_query(query="shape", shape="TagKey,TagValue")`), a host's
/// name and its provider endpoint (`shape="HostName,Url"`) — which states no grammar
/// whatsoever and is held to a `@length` bound alone.
///
/// The one expression this service's validator is recorded holding to the whole value. Every
/// OTHER expression this model declares — the ARN forms, the identifier grammars, and the
/// anchored `^.*$` of a branch name, an owner and a pagination cursor — is applied exactly as
/// the boundary's own walk applies it, which is also what keeps the cursor this service words
/// itself ([`super::validation`]) stated as that one sentence.
const OPEN_EXPRESSION: &str = ".*";

/// The characters a `.` does not match: the line terminators of the expression grammar the
/// validator in front of this service evaluates with — the line feed and carriage return, the
/// next-line character, and the line and paragraph separators.
const LINE_TERMINATORS: [char; 5] = ['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'];

/// What the open expression ADMITS where it has to account for the WHOLE value: a value of any
/// length carrying no line terminator, since every character of it has to be matched by a `.`
/// and a `.` matches none of them.
fn carries_no_line_terminator(value: &str) -> bool {
    !value.contains(LINE_TERMINATORS)
}

/// The class this service's validator holds a member to, keyed by the expression the MODEL
/// declares for that member, and `None` for an expression it applies as published.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    (declared == OPEN_EXPRESSION).then_some(carries_no_line_terminator as AdmittedValues)
}

/// The structures this model carries BELOW an operation input's own members, each named by the
/// member path it sits at.
///
/// A member schema carries its member's name and type rather than its target shape's members,
/// so the key and the value of a tag — both of them carrying the open expression — are reached
/// only once the shape holding them is named. Every operation of this model that takes tags
/// takes them at `Tags` (`CreateConnection`, `CreateHost`, `CreateRepositoryLink`,
/// `TagResource`), so one entry covers every element of the list at that member.
const NESTED_BODY_SHAPES: NestedBodyShapes = &[("tags", &crate::ops::types::Tag::SCHEMA)];

/// How one operation's request is read for the violations of the class above: a collecting
/// walk of `::service_common`, already instantiated for that operation's input shape.
type CollectingOutside = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// How one operation's request is read for the violations the BOUNDARY itself applies, with
/// every collection of scalars a clause may quote beside them.
type CollectingWalked =
    fn(&dyn ServerHttpProtocol, &RtRequest) -> (Vec<Violation>, HashMap<String, String>);

/// How one operation's request is read for the collections alone, for a refusal the boundary's
/// own walk found nothing in to render them from.
type RenderedLists = fn(&dyn ServerHttpProtocol, &RtRequest) -> HashMap<String, String>;

/// The violations of `Op`'s request outside the class this service's validator applies — as a
/// function of the request alone, so the deciding below is compiled once rather than once per
/// operation.
fn outside_the_applied_class<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    violations_outside_the_applied_class::<Op>(protocol, req, applied_class, NESTED_BODY_SHAPES)
        .into_iter()
        // The violation already carries the value a clause of this service quotes, so the
        // echo beside it is dropped.
        .map(|(violation, _echo)| violation)
        .collect()
}

/// The violations the boundary's own walk finds in `Op`'s request, with the collections a
/// grouped clause may quote — read from the ONE walk that owns every bound on them.
fn walked_violations<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> (Vec<Violation>, HashMap<String, String>) {
    refusing_violations_with_lists::<Op>(protocol, req)
}

/// One modelled operation of this service, served so that a value its member's open expression
/// does not account for END TO END is refused before the handler runs, and so that a clause
/// about a collection's elements is stated at the collection member.
///
/// It makes no routing decision and holds no state of its own: `served` is the operation this
/// service otherwise serves for the same key, built from the SAME shared engine, and a request
/// this layer has nothing to say about is handed to it untouched.
///
/// What the check needs of the operation it stands in front of is its input schema and the
/// walks over its request — nothing that varies at the TYPE level once those are in hand — so
/// they are held as values rather than as a type parameter: the decision below is then ONE
/// compiled body serving every operation of this service, instead of one per operation in a
/// binary that links every service of this workspace.
pub(super) struct ApplyingTheOpenExpression {
    /// The operation as this service otherwise serves it.
    served: Box<dyn ErasedOperation>,
    /// Its input schema: what the clause's element set and the list/map reading are read off.
    input_schema: &'static Schema,
    /// The class the boundary declares and does not apply, for this operation.
    outside: CollectingOutside,
    /// The constraints the boundary DOES apply, from the same shared collecting walk the
    /// framework's own refusal travels through.
    walked: CollectingWalked,
    /// The collections of the request on their own, for a refusal the walk found none in.
    rendered_lists: RenderedLists,
}

impl ApplyingTheOpenExpression {
    /// Serve `served` — the operation `Op` — behind this layer.
    pub(super) fn new<Op: Operation>(served: Box<dyn ErasedOperation>) -> Self {
        Self {
            served,
            input_schema: <Op as Operation>::INPUT_SCHEMA,
            outside: outside_the_applied_class::<Op>,
            walked: walked_violations::<Op>,
            rendered_lists: submitted_request_rendered_lists::<Op>,
        }
    }

    /// How this service refuses `req` when one of its values does not account for its member's
    /// open expression end to end, or when a constraint one of its collections' ELEMENTS broke
    /// is to be stated at that collection — and `None` for every other request, which is then
    /// served, and refused, exactly as it was before this layer.
    ///
    /// The protocol is read, used and dropped inside this one function, so nothing borrowed
    /// from the service definition is held across the caller's await.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let protocol = svc.definition().protocol();
        let outside = (self.outside)(protocol, req);
        let (walked, collections) = (self.walked)(protocol, req);
        // Nothing this layer can state is nothing for it to answer: a refusal whose clauses the
        // framework's own walk already writes where AWS writes them is left to the sequence
        // behind this layer, so no wording of this service moves.
        if outside.is_empty() && !self.states_a_grouped_clause(&walked) {
            return None;
        }
        // A clause stated at a COLLECTION quotes the collection that member held, which the
        // walk above renders as it collects — but a request the model's own constraints do not
        // refuse at all leaves that walk nothing to render, so a value only the applied class
        // refuses would be stated at its collection with no value half. That one case reads the
        // request's rendered positions on their own, under the same bounds the walk states.
        let collections = match collections.is_empty() {
            true => (self.rendered_lists)(protocol, req),
            false => collections,
        };
        // The two sets state ONE refusal: a request breaking a constraint the boundary applies
        // and one it declares and applies differently is one counted refusal with a clause for
        // each, the clauses placed where the input shape declares their members.
        let violations = stated_together(self.input_schema, walked, outside);
        let refused = stated_over_elements(
            &Refusal::Invalid(violations.clone()),
            &[self.input_schema],
            // The expression a clause quotes is the one the MODEL declares, for every member
            // but the connection ARN this service advertises its own expression for — which is
            // one of the clauses `super::validation` words itself, below.
            str::to_string,
            |member| collections.get(member).cloned(),
            // Nothing is withheld: this model marks no member `@sensitive`, so every clause
            // states the value it is about.
            |_| false,
            super::validation::stated_clause,
        );
        Some(svc.definition().refusal_response(
            ProtocolError::Invalid(violations),
            refused,
            req,
        ))
    }

    /// Whether the refusal `walked` carries has a clause this layer states at a COLLECTION
    /// member: a violation reported at a scalar ELEMENT of a collection this operation's input
    /// declares an element constraint set for.
    ///
    /// The element path, the map reading and the set are all the shared ones
    /// ([`list_of_element`], [`declares_map_member`], [`element_constraint_set`]) — the same
    /// readings the grouped statement itself makes — so this cannot answer `true` for a
    /// violation that statement would leave at its own member, nor `false` for one it groups.
    fn states_a_grouped_clause(&self, walked: &[Violation]) -> bool {
        let schemas = [self.input_schema];
        walked.iter().any(|violation| {
            list_of_element(&violation.path).is_some_and(|collection| {
                !declares_map_member(&schemas, collection)
                    && element_constraint_set(&schemas, collection).is_some()
            })
        })
    }
}

impl ErasedOperation for ApplyingTheOpenExpression {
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
            if let Some(refused) = self.refusal(svc, req) {
                return refused;
            }
            self.served.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the open expression admits a value of any length that carries no line terminator,
    /// and nothing else. The rows span every terminator the grammar names, each place one can
    /// sit in a value, and the whitespace that is NOT a terminator.
    #[test]
    fn the_open_expression_admits_no_line_terminator() {
        // (case, the value, whether the class admits it)
        let rows: [(&str, &str, bool); 14] = [
            ("the empty value", "", true),
            ("plain text", "retire-me", true),
            ("punctuation and spaces", "  env / prod (2024)  ", true),
            ("a tab, which is no line terminator", "two\tcolumns", true),
            (
                "a form feed, which is no line terminator either",
                "two\u{000C}columns",
                true,
            ),
            ("text outside ASCII", "ключ", true),
            ("a line feed inside the value", "line\nbreak", false),
            ("a line feed at the end of the value", "ends-here\n", false),
            ("a line feed at the start of the value", "\nstarts-here", false),
            ("a line feed as the whole value", "\n", false),
            ("a carriage return", "line\rbreak", false),
            ("a carriage return and a line feed together", "line\r\nbreak", false),
            ("the next-line character", "line\u{0085}break", false),
            ("the line separator", "line\u{2028}break", false),
        ];
        for (case, value, admitted) in rows {
            let actual = carries_no_line_terminator(value);
            assert_eq!(
                actual, admitted,
                "case {case:?}: expected the class to admit {value:?} = {admitted}, got {actual}"
            );
        }
        // The paragraph separator, asserted apart so the row count above stays the grammar's.
        assert!(
            !carries_no_line_terminator("line\u{2029}break"),
            "case \"the paragraph separator\": expected the class to refuse it"
        );
    }

    /// RULE: the class is applied to the OPEN expression alone; every other expression this
    /// model declares is the boundary's own to apply.
    ///
    /// The rows are this model's own expressions
    /// (`smithy_query(query="shape", shape="TagKey,ConnectionName,BranchName,AmazonResourceName,
    /// SyncConfigurationRoleArn")`), including the two an open one is easily confused with: the
    /// anchored dot repetition a branch name, an owner and a pagination cursor carry, and the
    /// class form a connection name carries, which admits a line break by construction.
    #[test]
    fn only_the_open_expression_carries_an_applied_class() {
        let open = applied_class(OPEN_EXPRESSION)
            .expect("the expression this model gives an unconstrained member has a class");
        assert!(
            !open("line\nbreak") && open("retire-me"),
            "case \"the open expression\": expected the line-terminator class"
        );
        for (case, declared) in [
            ("the anchored dot repetition", "^.*$"),
            ("the character-class form", r"^[\s\S]*$"),
            ("an any-service ARN", r"^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$"),
            ("a role ARN", r"^arn:aws(-[\w]+)*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$"),
            ("an identifier grammar", r"^[0-9A-Za-z]+[0-9A-Za-z_\\-]*$"),
            ("no expression at all", ""),
        ] {
            assert!(
                applied_class(declared).is_none(),
                "case {case:?}: expected no class of its own for {declared:?}"
            );
        }
    }

    /// RULE: the requirement set a grouped clause nests is read off the MODEL — every
    /// constraint the collection member's element shape declares, in the order a clause states
    /// them — so the set is the model's and nothing about it is written here.
    ///
    /// The expected set is `TagKey`'s own declaration (`smithy_query(query="shape",
    /// shape="TagKey")`: `@length 1..128`, `@pattern ".*"`).
    #[test]
    fn a_collection_member_nests_the_element_shapes_declared_set() {
        let declared = element_constraint_set(
            &[crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA],
            "tagKeys",
        )
        .expect("the element set of a collection of constrained scalars is read off the model");
        assert_eq!(
            declared,
            vec![
                ::smithy_server_runtime::ViolationKind::MaxLength(128),
                ::smithy_server_runtime::ViolationKind::MinLength(1),
                ::smithy_server_runtime::ViolationKind::Pattern(OPEN_EXPRESSION.to_string()),
            ],
            "case \"a list of tag keys\": expected the element shape's declared set, got \
             {declared:?}"
        );
        // A member that is no collection of constrained scalars earns no such set, so its
        // clause stays the framework's own.
        for (case, member) in [
            ("the ARN the same input binds", "resourceArn"),
            ("a member this input does not declare", "tags"),
        ] {
            assert!(
                element_constraint_set(
                    &[crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA],
                    member
                )
                .is_none(),
                "case {case:?}: expected no element set for {member:?}"
            );
        }
    }
}
