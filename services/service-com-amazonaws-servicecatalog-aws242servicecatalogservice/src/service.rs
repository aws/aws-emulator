// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-servicecatalog-aws242servicecatalogservice` service: how it claims requests and how it words the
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
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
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
//!
//! `override_operation` is taken for the one answer a layer in FRONT of the framework's own
//! deserialize -> validate -> handle sequence can give: a constraint clause about a
//! COLLECTION member states the collection the request carried, and one about a long value
//! states that value whole, where that sequence's validating walk has only a summary of the
//! size and an elided prefix ([`submitted_collections`]). It is not a re-route — the wrapper
//! delegates to the very operation the generated table names.
//!
//! The clause for the one constraint class that walk cannot report at all — a MAP KEY outside
//! the set its shape declares — lives beside it ([`property_map`]), applied by the handler the
//! key would otherwise be stored by.
//!
//! `override_refusal` words every constraint refusal the framework's own channel answers — the
//! ones that pass restates nothing in — and what it states there are the DESCRIPTORS a clause
//! prints: the expression a `@pattern` requirement quotes ([`published_patterns`]) and the
//! value set an enumerated member's clause lists ([`stated_descriptors`]), both of which the
//! pass states too, so the two layers print one descriptor. The member path of the one
//! operation this service states at a name of its own is stated in FRONT of that operation,
//! since this seam is handed no operation ([`stated_descriptors`]).

pub(crate) mod property_map;
mod published_patterns;
mod stated_descriptors;
mod submitted_collections;

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-servicecatalog-aws242servicecatalogservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The operations whose constraint refusals state the COLLECTION, and the whole value,
    /// the request carried, where the framework's own walk has only a summary of the size or
    /// an elided prefix ([`submitted_collections`]). Keyed by the routing key the protocol
    /// resolves — the key the generated table uses — and built from the SAME shared engine, so
    /// a wrapped operation reads and writes the one store.
    quoting_submitted_collections: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            quoting_submitted_collections:
                submitted_collections::quoting_submitted_collections(&engine),
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service signs as `servicecatalog` — a signing name it SHARES with Service
        // Catalog AppRegistry
        // (`services/service-com-amazonaws-servicecatalogappregistry-aws242appregistry`,
        // sigv4Name `servicecatalog`, endpointPrefix `servicecatalog-appregistry`,
        // `restJson1`). The router's routing key comes from the SigV4 credential scope
        // first, so both services resolve to `servicecatalog` and matching on the signing
        // name ALONE makes both claim every request — which the router answers `500
        // AmbiguousService` for, an error code AWS has no notion of, for this service's
        // traffic as well as the peer's.
        //
        // So the claim is narrowed to this service's own modelled wire surface, by the
        // one rule `service-common` states for every service under a shared signing name.
        // This model declares only RPC protocols (`smithy_query(query="service_info")`:
        // protocols `["awsJson1_1", "rpcv2Cbor"]`) and carries no `smithy.api#http`
        // binding anywhere, so every one of its 90 operations names the service and the
        // operation out of band — in `X-Amz-Target:
        // AWS242ServiceCatalogService.<OperationName>` on a `POST /` for the JSON form,
        // and in the path `POST /service/AWS242ServiceCatalogService/operation/<Operation>`
        // for the CBOR one. The generated `ROUTE_PATH_SEGMENTS` is EMPTY for exactly such
        // a model ("no constraint"), which is what made this service claim its peer's
        // paths too. `claims_request` therefore claims a request only when the service
        // its RPC wire form NAMES is this one — whichever of the two forms it is in —
        // leaving AppRegistry's `/applications/…`, `/attribute-groups/…`,
        // `/configuration`, `/sync/…` and `/tags/…` space to it alone; and a request that
        // names THIS service while addressing one of those paths contradicts itself, so
        // the shared rule gives it to neither.
        service_common::claims_request(
            parts,
            self.entry.identity().signing_name(),
            crate::ROUTE_PATH_SEGMENTS,
            Some(self.entry.identity().shape_id()),
        )
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the operation named here is the one the generated routing table
        // holds for this request's own key, wrapped so that a constraint clause states the
        // collection — and the whole value — the request carried, which the framework's own
        // deserialize -> validate -> handle sequence has only a summary of
        // ([`submitted_collections`]). A request that clause changes nothing about is handed
        // to that very operation untouched.
        //
        // The routing key is resolved in the codec the request is SERVED in — this model
        // declares two (`awsJson1_1`, `rpcv2Cbor`) and each request names the service and the
        // operation in the one it travels in — so both wire forms reach the same wrapper
        // rather than only the first-declared one. A request the protocol names NO key for
        // declines here, leaving the generated table's own routing untouched.
        let key = self
            .definition()
            .wire_protocol(req)
            .protocol()
            .routing_key(req)
            .ok()?;
        self.quoting_submitted_collections.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // A value one of this model's own constraints does not admit is refused at the REQUEST
        // BOUNDARY, ahead of any handler, and this seam is where the refusals that pass
        // restates nothing in are worded. The envelope is NOT restated: same HTTP 400, same
        // `ValidationException` code, same `N validation error(s) detected: ` prefix, same
        // `Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>`
        // clause, same member paths and the same requirement sentences. What this service
        // states is the RENDERING of two of that clause's interpolated slots, each a value a
        // client matches verbatim:
        //
        // * the REQUIREMENT slot for a `@pattern`: the expression is quoted as this service
        //   PUBLISHES it for the violated member's shape ([`published_patterns`]), which is the
        //   model's own text for almost every shape of this model and that text less its
        //   closing anchor for the identifier grammar published that way. The CHECK is
        //   unchanged: it still runs the model's pattern as written. The collection pass states
        //   the same rendering, so a refusal it answers quotes the same expression this one
        //   does.
        // * the VALUE slot for an EMPTY collection whose `@length` a request broke: the
        //   collection as the request carried it (`{}` for an empty map, `[]` for an empty
        //   list), never the walk's own `<n> entries` / `<n> items` summary, which is text no
        //   caller sent. This seam is handed the violations and NOT the request they were found
        //   in, so the collections it can state are the ones that summary determines
        //   completely; a summary of any other size needs the request's own elements, which is
        //   what [`submitted_collections`] states from the request itself.
        //
        // Both renderings are shared by every service on a JSON protocol (this one answers
        // awsJson1_1 and rpcv2Cbor), so both are reached in `service-common` rather than
        // spelled here. An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure and is not this service's to restate.
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        stated_descriptors::refusal(violations.clone())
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
