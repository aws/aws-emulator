// SPDX-License-Identifier: CC0-1.0

//! The halves of a constraint refusal that only the REQUEST can state: the VALUE a clause
//! quotes, the COLLECTION a clause about a collection member quotes, and the clause a
//! constraint broken by one of a list's ELEMENTS earns.
//!
//! # The rule
//!
//! A clause QUOTES the value the request carried at the member it is stated at, however
//! long that value was: the framework's validating walk stores a value too long to
//! interpolate as a byte-bounded prefix plus `... [<n> bytes]`
//! (`vendor/smithy-schema-server/src/constraints.rs`), which is text no caller sent and
//! AWS never emits, so the value half is restored from the echo this layer's own read of
//! the request collected
//! ([`::service_common::validation_message::quoting_the_whole_submitted_value`]).
//!
//! A clause names the value of the MEMBER it is stated at. For a collection member that
//! value is the collection itself — `[<element>, …]` for a list, `{}` for a map with no
//! entry — while the framework's validating walk checks a collection's own `@length` ON
//! the member, before it descends into the elements, and has no rendering for the value
//! there: it summarises the size instead (`<n> items`, `<n> entries`,
//! `vendor/smithy-schema-server/src/constraints.rs`), which is text no caller sent. And a
//! constraint the ELEMENTS broke is reported by that walk once per offending element, at
//! `<collection>.<position>.member`, naming only the constraint that element broke, where
//! WAF states ONE clause at `<collection>`, quoting the whole list and listing every
//! constraint the element shape declares — so one list whose elements are at fault is one
//! validation error about one member, and a caller is told what every element of that
//! collection has to satisfy.
//!
//! # Why a wrapper
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is
//! handed the violations ALONE and never the request they were found in, so neither
//! value can be recovered there: it states the one collection the walk's own summary
//! determines completely, the EMPTY one, and leaves the rest to this layer — which has
//! the request and can re-read it. The two word the refusal through the SAME reporter
//! (`crate::state::constraint_envelope` and its request-holding sibling
//! `crate::state::constraint_envelope_quoting_collections`), so a member refused on
//! either path reads identically.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and
//! the collections come from the tree's one shared collecting walk
//! (`service_common::validation::refusing_violations_with_mapped_echoes`, which runs the
//! protocol's own deserializer and the framework's own `constraints::validate` and owns
//! every bound on what one clause may quote), the grouping, the element sets and the
//! envelope are `service_common::validation_message`'s, each clause is the framework's own
//! [`Violation::message`], and the status and the wire envelope come from the framework's
//! refusal channel. A request that breaks no constraint is handed to the operation
//! untouched, which still owns the whole deserialize -> validate -> handle -> serialize
//! sequence.
//!
//! The one requirement that walk DECLARES and cannot APPLY is collected here beside its own
//! violations ([`super::applied_patterns`]: the class WAF's validator holds a free-text
//! member to, which the open expression the model publishes for it merely generalises), so a
//! request breaking both is ONE counted refusal with a clause for each, stated in the order
//! this service states them.
//!
//! # Where it sits in the order
//!
//! Behind the preconditions WAF takes AHEAD of the request boundary — the namespace a
//! `Scope` resolves in and the resource a request addresses ([`super::scope_gate`],
//! [`super::reference_gate`]), which call [`stated_refusal`] once their own judgement
//! passes — and in front of the operation, which is exactly where the boundary walk
//! itself refuses. An operation WAF takes no such precondition about is served behind
//! [`ConstraintGate`], so no operation of this service words that refusal differently.
//!
//! The cost is DELIBERATE: the request's body is read again here, because the framework
//! hands no already-built input to an operation.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::unapplied_patterns::stated_together;
use ::service_common::validation::{
    modelled_instant, refusing_violations_with_mapped_echoes_printing, PrintedStructures,
    SubmittedEcho,
};
use ::service_common::validation_message::{
    quoting_the_submitted_collection, quoting_the_whole_submitted_value,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refused, Service, Violation,
};
use std::collections::HashMap;

/// WAF's answer to `req` for the constraints `Inner`'s input declares, or `None` when
/// those constraints refuse nothing — in which case the operation behind this is served.
///
/// `None` as well for a body the framework's own deserializer cannot read at all: there
/// is no built input to walk, so the refusal is left to the framework sequence, which
/// answers it in its own envelope through `Service::override_refusal`.
///
/// The service definition is read, used and dropped inside this one function:
/// `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across a caller's await
/// would make that future non-`Send`.
pub(super) fn stated_refusal<Inner: Operation>(
    svc: &dyn Service,
    req: &RtRequest,
) -> Option<RtResponse> {
    // The lists come back beside the violations from the ONE read of the request: a
    // clause stated AT a collection member quotes the value that member held, which no
    // violation carries, and a clause about a collection's own `@length` quotes it from
    // the echo recorded for that member. The collection is RENDERED from the member
    // positions the walk reached rather than rebuilt from the request's string leaves, so a
    // list whose elements are STRUCTURES is quoted too — each element printed over every
    // member its shape declares, an unset one as `null`, which is the form this service
    // renders a structure in everywhere else (`crate::state::rendered_structure`). An
    // instant keeps the form the model spells on the wire.
    let (refusing, submitted) = refusing_violations_with_mapped_echoes_printing::<Inner>(
        svc.definition().protocol(),
        req,
        PrintedStructures::MembersDeclared,
        modelled_instant,
    );
    // The requirement that walk DECLARES and does not apply: a free-text member's open
    // expression, which WAF's own validator measures against the whole value
    // ([`super::applied_patterns`]). It is collected here so that one request breaking both
    // is ONE counted refusal with a clause for each, worded through the same reporter.
    let outside = super::applied_patterns::violations_outside_the_class_applied::<Inner>(
        svc.definition().protocol(),
        req,
    );
    // Everything from here on is one body for the whole service rather than one per
    // operation: what is per operation is the READ above and the input shape the element
    // sets are looked up in, and this binary links every operation of every service.
    stated(svc, req, refusing, outside, &submitted, Inner::INPUT_SCHEMA)
}

/// [`stated_refusal`]'s body, over what one read of the request found: the refusal WAF
/// answers for it, or `None` when those constraints refuse nothing.
fn stated(
    svc: &dyn Service,
    req: &RtRequest,
    refusing: Vec<(Violation, SubmittedEcho)>,
    outside: Vec<(Violation, SubmittedEcho)>,
    submitted: &HashMap<String, String>,
    input_schema: &'static Schema,
) -> Option<RtResponse> {
    if refusing.is_empty() && outside.is_empty() {
        return None;
    }
    let quoted = |pairs: Vec<(Violation, SubmittedEcho)>| -> Vec<Violation> {
        pairs
            .into_iter()
            .map(|(violation, echo)| {
                // Two restorations over the one echo, and they touch different clauses: the
                // COLLECTION one replaces the walk's size summary, and the VALUE one replaces
                // the walk's elision of a value with the bytes the request carried.
                let quoted = quoting_the_submitted_collection(violation, echo.clone());
                quoting_the_whole_submitted_value(quoted, &echo)
            })
            .collect()
    };
    // The members in the order the operation's input declares them, so a clause the boundary
    // walk could not see is stated where its member sits rather than after everything that
    // walk did see, and a member's expression clause before its bounds — which is the order
    // this service states two clauses about one value in
    // (`crate::state::constraint_clauses`).
    let violations: Vec<Violation> =
        stated_together(input_schema, quoted(refusing), quoted(outside));
    let message = crate::state::constraint_envelope_quoting_collections(
        &violations,
        |collection| submitted.get(collection).cloned(),
        input_schema,
    )?;
    Some(svc.definition().refusal_response(
        ProtocolError::Invalid(violations),
        Some(Refused {
            // The code stays the one the protocol picks for this class, exactly as
            // `override_refusal` leaves it: only the message is this service's.
            code: super::VALIDATION_EXCEPTION_CODE.to_string(),
            message,
        }),
        req,
    ))
}

/// One operation, served so that a constraint refusal states the collection the request
/// carried — for the operations WAF takes no precondition about ahead of the request
/// boundary, which are therefore served behind nothing else.
///
/// Generic over what it wraps, which is the operation as the service otherwise serves it:
/// `crate::service` wires it around the operation built from the shared engine, so the
/// store a request does reach is the one store.
pub struct ConstraintGate<Inner: Operation> {
    operation: Inner,
}

impl<Inner: Operation> ConstraintGate<Inner> {
    /// Gate `operation` — already constructed from the shared engine.
    pub fn over(operation: Inner) -> Self {
        Self { operation }
    }
}

impl<Inner: Operation + ErasedOperation> ErasedOperation for ConstraintGate<Inner> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // A blob member's base64 text is read the way WAF reads it, by the walk below
            // and by the operation behind it alike — the same request either way
            // ([`crate::service::blob_text`]).
            let canonical = crate::service::blob_text::with_blob_text_canonical(req);
            let req = canonical.as_ref().unwrap_or(req);
            if let Some(response) = stated_refusal::<Inner>(svc, req) {
                return response;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}
