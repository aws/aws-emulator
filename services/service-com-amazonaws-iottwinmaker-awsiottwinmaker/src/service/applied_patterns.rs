// SPDX-License-Identifier: CC0-1.0

//! The class this endpoint's request validator holds a member to where it is NARROWER than
//! the `@pattern` the model publishes for it, applied before any handler of this service
//! runs.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value outside it is refused
//! with the modelled `ValidationException` (HTTP 400) naming the member and quoting the
//! expression, before any state this service holds is looked at.
//!
//! The framework's constraint walk applies such an expression the way Smithy specifies one, a
//! FIND: the expression must match SOMEWHERE in the value
//! (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here). The validator in
//! front of this endpoint measures the OPEN expression this model gives its free-text members
//! against the WHOLE value instead, with a `.` matching no line terminator — so a value
//! carrying one is refused there and admitted here: `.*` finds its empty match in any string
//! at all. Such a value travelled into a handler and was answered from a state lookup — a
//! refusal of another class, naming another member, where a constraint clause about the
//! member the value was sent at is what the endpoint answers.
//!
//! # Where the rule lives
//!
//! In the tree's one home for it: `::service_common::unapplied_patterns`, whose
//! [`violations_outside_the_applied_class_everywhere`] is the entry point for exactly this
//! case — a validator holding a member to a class the model does not publish, because the
//! published expression merely GENERALISES it. What is stated here is only WHICH class that
//! validator applies to WHICH declared expression ([`applied_class`]), as that seam takes it:
//! a predicate over the value, keyed by the expression the MODEL declares, so no member and
//! no operation is named here and a model refresh needs no edit.
//!
//! The walk is the one that reaches EVERY position of the built request rather than the
//! positions an input schema can name: a free-text member of this model sits inside a value
//! tree whose shape and depth the REQUEST chooses — a `DataValue` inside the `listValue` of a
//! `DataValue` inside the `mapValue` of another, under a property of a component of an entity
//! — so there is no list of member paths that could name them all.
//!
//! What is this service's OWN stays where it already is: the words such a refusal is stated
//! in are [`super::stated_refusal`]'s — the one statement every constraint refusal of this
//! service is worded through — and the code and status are the ones the framework's own
//! refusal channel answers an input-constraint violation with.
//!
//! # Why a wrapper
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so a class cannot be applied there: it has to be applied to the
//! REQUEST, against the input schema of the operation the request named. A per-operation
//! wrapper has both, which is why this is one. It sits in FRONT of the wrapper that quotes
//! submitted values ([`super::submitted_values`]), so a request carrying no value outside the
//! class is handed on untouched and every refusal of this service that does not turn on the
//! class is answered exactly as it was before this layer existed.

use std::collections::HashMap;
use std::marker::PhantomData;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::service_common::front_door::worded_rejection;
use ::service_common::quoted_refusals::restored_values_and_collections;
use ::service_common::unapplied_patterns::{
    stated_together, violations_outside_the_applied_class_everywhere, AdmittedValues,
};
use ::service_common::validation::{
    refusing_violations_with_mapped_echoes_quoting_up_to, submitted_request_lists, SubmittedEcho,
};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Service, Violation,
};

/// The expression this model gives a member whose text is FREE — a selected property name, a
/// filter's property name and operator, a string value, an external id, a page token, a
/// scene capability — which publishes no grammar at all
/// (`smithy_query(query="shape", shape="String,NextToken,SceneCapabilities")`: every one of
/// them declares `@pattern(".*")`).
const OPEN_EXPRESSION: &str = ".*";

/// The characters a `.` does not match: the line terminators of the expression grammar AWS
/// validates with — the line feed and carriage return, the next-line character, and the line
/// and paragraph separators.
const LINE_TERMINATORS: [char; 5] = ['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'];

/// What the open expression ADMITS where it is measured against the whole value: a value of
/// any length carrying no line terminator, since every character of it has to be matched by a
/// `.` and a `.` matches none of them.
fn carries_no_line_terminator(value: &str) -> bool {
    !value.contains(LINE_TERMINATORS)
}

/// The class this endpoint's validator applies to a member, keyed by the expression the MODEL
/// declares for that member, and `None` for an expression it applies as published.
///
/// The ONE entry is the open expression above: every other expression this model declares
/// states a grammar of its own, which the boundary's own walk applies.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    (declared == OPEN_EXPRESSION).then_some(carries_no_line_terminator as AdmittedValues)
}

/// One modelled operation of this service, served so that a value outside the class its
/// validator applies is refused before the operation runs.
///
/// It makes no routing decision and holds no state of its own: `served` is the operation the
/// generated routing table names for this key, already wrapped as this service otherwise
/// serves it, and a request this wrapper has nothing to say about is handed to it untouched.
struct ApplyingTheClass<Op> {
    /// The operation as this service otherwise serves it.
    served: Box<dyn ErasedOperation>,
    /// The operation this wrapper stands in front of, carried as a TYPE alone: the check
    /// needs its input shape to read the request into and its input schema to place the
    /// clauses, and nothing else.
    operation: PhantomData<fn() -> Op>,
}

impl<Op: Operation> ApplyingTheClass<Op> {
    /// How this service refuses `req` when one of its values is outside the class its
    /// validator applies to that member — and `None` when every value is inside it, which
    /// leaves the request, and every refusal the wrapper behind this one states, exactly
    /// where they were.
    ///
    /// The walk's own violations are collected only once there IS such a value, so a request
    /// this layer has nothing to say about pays for no second reading of it.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        // The codec the request is SERVED in, read from the service definition the way the
        // framework's own refusal path reads it.
        let protocol = svc.definition().protocol();
        let outside: Vec<Violation> =
            violations_outside_the_applied_class_everywhere::<Op>(protocol, req, applied_class)
                .into_iter()
                // The violation already carries the value a clause of this service quotes, so
                // the echo beside it is dropped.
                .map(|(violation, _echo)| violation)
                .collect();
        if outside.is_empty() {
            return None;
        }
        // The constraints the boundary DOES apply, from the same shared collecting walk every
        // refusal of this service travels through, so a request breaking both classes is ONE
        // counted refusal stating a clause for each.
        let (refusing, mut collections) = refusing_violations_with_mapped_echoes_quoting_up_to::<Op>(
            protocol,
            req,
            super::submitted_values::MAX_QUOTED_VALUE,
        );
        // A clause stated AT a collection member quotes the collection the request carried,
        // and the walk above reads one only for a violation IT found on an element — so the
        // lists are read here, where a clause about an element of one is being stated. Read
        // only on the path that refuses, so a served request pays nothing for them.
        collections.extend(submitted_request_lists::<Op>(protocol, req));
        stated(
            svc,
            req,
            <Op as Operation>::INPUT_SCHEMA,
            refusing,
            &collections,
            outside,
        )
    }
}

/// [`ApplyingTheClass::refusal`]'s body over what one read of the request found: the refusal
/// this service answers with, or `None` when nothing can be stated at all.
///
/// `schema` rather than a type parameter: the body is about the violations and the response,
/// not about the operation, and one copy of it per operation of every service an emulator
/// links is what a generic body costs.
fn stated(
    svc: &dyn Service,
    req: &RtRequest,
    schema: &'static Schema,
    refusing: Vec<(Violation, SubmittedEcho)>,
    collections: &HashMap<String, String>,
    outside: Vec<Violation>,
) -> Option<RtResponse> {
    // The two restoring rules every clause of this service is stated under
    // (`super::submitted_values`): the value half of an ELIDED clause and the collection half
    // of one stated at a collection member.
    let walked = restored_values_and_collections(refusing);
    let violations = stated_together(schema, walked, outside);
    let refusal = Refusal::Invalid(violations.clone());
    let refused =
        super::stated_refusal::as_stated(&refusal, &|member| collections.get(member).cloned())?;
    Some(worded_rejection(svc, req, violations, refused))
}

impl<Op: Operation> ErasedOperation for ApplyingTheClass<Op> {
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

/// `served` — one already-wrapped modelled operation — served behind this check.
#[must_use]
pub(super) fn applying_the_class_of<Op: Operation>(
    served: Box<dyn ErasedOperation>,
) -> Box<dyn ErasedOperation> {
    Box::new(ApplyingTheClass::<Op> {
        served,
        operation: PhantomData,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the open expression admits every single-line value and no other, because it is
    /// measured against the WHOLE value and a `.` matches no line terminator.
    ///
    /// The rows differ along what the rule generalises over: WHICH line terminator of the
    /// grammar the value carries, WHERE in the value it sits, and the single-line values a
    /// free-text member of this model is otherwise filled with.
    #[test]
    fn the_open_expression_admits_every_single_line_value_and_no_other() {
        let rows: &[(&str, &str, bool)] = &[
            ("a property name", "Temperature", true),
            ("a filter operator", "=", true),
            ("a value with no character at all", "", true),
            ("a tab, which is no line terminator", "one\ttwo", true),
            ("a page token's base16 text", "6e6f742d612d746f6b656e", true),
            ("an operator with a line feed appended", "=\n", false),
            ("a line feed in the middle", "Temp\nerature", false),
            ("a carriage return at the end", "Temperature\r", false),
            ("a carriage return and line feed pair", "one\r\ntwo", false),
            ("the next-line character", "one\u{0085}two", false),
            ("the line separator", "one\u{2028}two", false),
            ("the paragraph separator", "one\u{2029}two", false),
        ];
        for (case, value, admitted) in rows {
            let class = applied_class(OPEN_EXPRESSION).expect("the open expression has a class");
            let answered = class(value);
            assert_eq!(
                answered, *admitted,
                "case {case:?}: expected admitted={admitted}, got {answered} for {value:?}"
            );
        }
    }

    /// RULE: only the OPEN expression has a class of its own — every other expression this
    /// model declares states a grammar the boundary's own walk applies, and is left to it.
    ///
    /// The rows are this model's own expressions
    /// (`smithy_query(query="shape", shape="Name,ComponentPath,EntityId,QueryStatement,Expression")`),
    /// including the one that admits a value written across LINES, which is why the class
    /// above cannot be applied to every expression alike.
    #[test]
    fn only_the_open_expression_has_an_applied_class() {
        let declared: &[&str] = &[
            r"^[a-zA-Z_\-0-9]+$",
            r"^[a-zA-Z_\-0-9/]+$",
            r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|^[a-zA-Z0-9][a-zA-Z_\-0-9.:]*[a-zA-Z0-9]+$",
            r"^[\s\S]+$",
            r"^(^\$\{Parameters\.[a-zA-z]+([a-zA-z_0-9]*)}$)$",
        ];
        for expression in declared {
            assert!(
                applied_class(expression).is_none(),
                "case {expression:?}: an expression stating its own grammar is applied as \
                 published, so it has no class here"
            );
        }
        assert!(
            applied_class(OPEN_EXPRESSION).is_some(),
            "the open expression states no grammar, so the validator's own class applies"
        );
    }
}
