// SPDX-License-Identifier: CC0-1.0

//! Serving a request PAST the framework's constraint walk, for the one class of modelled
//! requirement a service does NOT apply on the wire.
//!
//! A model may declare a bound the real service does not enforce — a documentation bound,
//! which recorded behaviour shows SERVED rather than refused. No handler can admit such a
//! value: the walk that refuses it is model-driven and runs inside the framework's own
//! deserialize -> validate -> handle -> serialize sequence
//! (`vendor/smithy-server-runtime/src/operation.rs`), before any handler is reached. The only
//! layer that can is one in FRONT of that sequence, which every such service already has — the
//! door it takes its pre-handler decisions at — so what each of them needs is the same two
//! steps, and they are here rather than in each crate:
//!
//! * [`only_unapplied_requirements`] — whether the walk refuses this request and everything it
//!   found is a requirement the service does not apply. The violations come from the
//!   framework's OWN deserializer and constraint walk ([`crate::validation::refusing_violations`],
//!   the shared collector), so this and the walk behind it cannot find a different set; WHICH
//!   requirements go unapplied is the service's own answer, asked per violation.
//! * [`served_past_the_walk`] — the same three steps that sequence runs, with the walk between
//!   the read and the handler left out: read the input through the service's protocol, call the
//!   operation's `handle`, serialize its output or its modelled error.
//!   [`served_past_the_walk_through`] is the same for a service that serves its protocol in more
//!   than one ENCODING and answers a request in the encoding it arrived in.
//!
//! Nothing here decides anything about a model. A service passes the predicate that names its
//! own unapplied requirements and the operation to serve; the body, the bound on how many
//! violations one judgement reads
//! ([`crate::validation::MAX_VIOLATIONS`], the ceiling the framework's own walk collects under)
//! and the rendering of a modelled error are shared, so two services cannot serve one such
//! request two ways.
//!
//! THE HOME for these two steps. The service crates below each carry their own inlined copy,
//! written before this module existed, and are to be MIGRATED onto it rather than copied again:
//! `appconfig-amazonappconfig` (`service/unenforced_treatments_bound.rs`),
//! `kinesisvideosignaling-awsacuitysignalingservice` (`service/unenforced_member_patterns.rs`)
//! and `cloudwatch-graniteserviceversion20100801` (`service.rs`). Each migration is that
//! service's own change, because each has to be re-checked against its own recordings.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::Violation;
use smithy_server_runtime::{
    DeserializableStruct, Operation, OperationContext, ServerHttpProtocol, Service,
};

/// Whether `req` is one to serve past the constraint walk: the walk refuses it, and every
/// violation it found is a requirement `unapplied` names.
///
/// A body no codec can read yields no violations and so is NOT served here: it is left to the
/// framework's own sequence, which answers it in its own envelope. A walk that filled its
/// collecting bound may have stopped before a requirement the service DOES apply, so a set at
/// that bound is refused rather than served — the fail-safe direction.
#[must_use]
pub fn only_unapplied_requirements<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    unapplied: impl Fn(&Violation) -> bool,
) -> bool {
    let violations = crate::validation::refusing_violations::<Op>(protocol, req);
    if violations.is_empty() || violations.len() >= crate::validation::MAX_VIOLATIONS {
        return false;
    }
    violations.iter().all(unapplied)
}

/// Serve `req` HERE, past the walk that would have refused it for a requirement the service
/// does not apply — or `None` for a body that does not READ as the operation's input at all,
/// which the framework's own sequence answers.
///
/// The SAME three steps that sequence runs, so the behaviour answered is still the operation's
/// own; only the walk between the read and the handler is left out.
pub async fn served_past_the_walk<Op: Operation>(
    operation: &Op,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    // The protocol is read, used and dropped inside each statement: `&dyn
    // ErasedServiceDefinition` is not `Sync`, so holding one across the await below would make
    // this future non-`Send`.
    let input = {
        let protocol = svc.definition().protocol();
        read_input::<Op>(protocol, req)
    }?;
    // The handler's future is awaited through a POINTER: this body is compiled once per
    // operation that is served past the walk, so a future carrying the whole handler's state
    // inline would make each of those copies as large as its handler.
    let answered = Box::pin(operation.handle(input, ctx)).await;
    let protocol = svc.definition().protocol();
    Some(answered_through::<Op>(protocol, svc, req, answered))
}

/// [`served_past_the_walk`] through the protocol `protocol` rather than the service's
/// model-derived one: the same three steps, for a service that serves one protocol in more than
/// one ENCODING and answers a request in the encoding it arrived in.
///
/// The protocol is held across the await, so the caller passes one that outlives the request —
/// a process-wide codec built once — rather than one borrowed from the service definition,
/// which is not `Sync`.
pub async fn served_past_the_walk_through<Op: Operation>(
    protocol: &(dyn ServerHttpProtocol + Sync),
    operation: &Op,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    let input = read_input::<Op>(protocol, req)?;
    let answered = Box::pin(operation.handle(input, ctx)).await;
    Some(answered_through::<Op>(protocol, svc, req, answered))
}

/// What the operation answered, encoded through `protocol`: its output, or its modelled error
/// through the shared renderer, so a failure answered here and the same failure answered from
/// the framework's sequence are one response.
fn answered_through<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    svc: &dyn Service,
    req: &RtRequest,
    answered: Result<Op::Output, Op::Error>,
) -> RtResponse {
    match answered {
        Ok(output) => protocol
            .serialize_output(&output, Op::OUTPUT_SCHEMA, Op::NAME, Op::SUCCESS_STATUS)
            .unwrap_or_else(|error| svc.definition().framework_error_response(error, req)),
        Err(error) => crate::event_stream::error_response(protocol, &error),
    }
}

/// `req` read into `Op`'s input shape through the service's own protocol, or `None` when it
/// does not read as that input at all.
///
/// Deliberately NOT validated: that is the whole point of this module.
fn read_input<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<Op::Input> {
    let mut deserializer = protocol.deserialize_input(req, Op::INPUT_SCHEMA).ok()?;
    let read = <Op::Input as DeserializableStruct>::deserialize(&mut *deserializer);
    drop(deserializer);
    read.ok()
}
