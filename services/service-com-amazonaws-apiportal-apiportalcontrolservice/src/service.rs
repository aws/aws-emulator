// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-apiportal-apiportalcontrolservice` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — EDITED HERE. The routing key and the handler stay the
//!   generated table's; every modelled operation is served behind the shared
//!   quoted-refusals wrapper, so a clause that states a value states the one the
//!   request carried rather than the validating walk's own summary of it (see
//!   [`submitted_values`]). That wrapper is also the door in FRONT of the framework's
//!   request walk, where the two decisions a walk-driven refusal cannot express are
//!   taken: the resource-owner scope a read is addressed at ([`resource_owner_scope`])
//!   and the declared length of a query-bound collection this endpoint serves rather
//!   than refuses ([`unapplied_query_collection_bounds`]).
//! - `override_refusal` — EDITED HERE. How this service words a request the framework
//!   refused before any handler ran: the modelled `BadRequestException` over the
//!   framework's own constraint envelope, with an enumerated type's admissible values listed
//!   the way this front door lists one ([`enum_value_sets`]). See the inline note on that
//!   method.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

pub mod enum_value_sets;
pub mod portal_preview;
pub mod resource_owner_scope;
pub mod submitted_values;
pub mod unapplied_query_collection_bounds;

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The error code this service answers a request that broke one of the model's own
/// constraints with.
///
/// `BadRequestException` is the ONE client-input error this service declares — "the
/// request is not valid; the message identifies the field or value that failed
/// validation" (`smithy_query(query="shape", shape="BadRequestException")`), modelled on
/// every operation that takes input and `@httpError 400`. The model declares no
/// `ValidationException` at all, so the framework's default code for a boundary refusal
/// names a shape no client of this service can catch; restated here because
/// `override_refusal` replaces the code and the message together.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// The `com-amazonaws-apiportal-apiportalcontrolservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The route that answers at the preview address a portal reports
    /// ([`portal_preview`]), built from the SAME shared engine, so the page it renders is
    /// the stored portal every modelled operation reads.
    portal_preview: portal_preview::PortalPreviewRoute<Eng>,
    /// The same modelled operations the generated table holds, each served so that a
    /// constraint clause that states a value states the one the request carried
    /// ([`submitted_values`]). Keyed by the routing key the protocol resolves — the key the
    /// generated table uses — and built from the SAME shared engine, so a wrapped operation
    /// reads and writes the one store.
    submitted_values: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            submitted_values: submitted_values::operations(&engine),
            portal_preview: portal_preview::PortalPreviewRoute::new(Arc::clone(&engine)),
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // The preview a portal reports (`preview.previewUrl`) is addressed by its PATH: the
        // path this service itself minted, under the plane segment that is this service's
        // alone, on whatever host the client reached this emulator at. A request for it may
        // resolve no routing key of its own — a client holding a URL addresses it by
        // address, which names no service — so this claim is what decides that this
        // service's model, protocol and envelope answer it. It opens no surface:
        // `can_handle` only selects the service, and the router then authenticates the
        // request against the schemes the operation it resolves declares, which for this
        // path is the preview route's own SigV4
        // ([`portal_preview::PortalPreviewRoute::auth_schemes`]).
        if portal_preview::claimed(parts) {
            return true;
        }
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Every request is served by the operation the generated table resolves for it —
        // NOT a re-route: the key is the one that table's own protocol reads, and the
        // operation it names is the one served, behind the shared quoted-refusals wrapper
        // ([`submitted_values`]) so a constraint clause that states a value states the one
        // the caller submitted rather than the validating walk's count summary or elision
        // of it. A key the model does not name resolves to `None` here exactly as it does
        // in the generated table, so the router's routing-error path is unchanged.
        // The preview a portal reports addresses a path this service minted and no modelled
        // operation names, so it is served by the route in [`portal_preview`] — through this
        // seam rather than the routing-error one, because the router authenticates the
        // operation it resolved here before running it, which is what puts the stored portal
        // that page renders behind the emulator's own front door.
        if portal_preview::addressed(req) {
            return Some(&self.portal_preview);
        }
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.submitted_values.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service state it as this service states it.
        //
        // The CODE is this service's: the model declares no shape by the name the
        // framework's default picks, so a client catching the error every operation here
        // models would not catch that refusal at all and it would escape the client's
        // validation branch. Both travel together, because a client branches on the code.
        //
        // An authentication refusal keeps the framework's wording and its 403: it is not
        // an input-constraint failure, and this service models no error for it either.
        //
        // The words are [`submitted_values`]'s, the one wording body of this service: the
        // pre-handler layer that serves every modelled operation words a refusal through
        // that same body — it re-reads the request, so a clause there can also state the
        // collection or the whole value the caller submitted — and this seam, which is
        // handed the violations alone, words what can be stated without the request. So a
        // refusal reads the same whichever of the two answered it.
        submitted_values::stated(refusal)
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}
