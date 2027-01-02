// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-codestarconnections-codestar-connections-20191201` service: how it claims requests and how it words the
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
//! - `can_handle` — which requests this service claims. EDITED HERE: the framework's
//!   default (the request's resolved route key equals this service's signing name),
//!   plus a request whose `X-Amz-Target` names this service, which the framework's
//!   routing-key fallback misreads for this service's dotted target prefix.
//! - `override_operation` — which operation serves a request. EDITED HERE: the
//!   operation is resolved from the LAST segment of `x-amz-target`, so a client whose
//!   target prefix carries dots of its own (the fully qualified Coral service name,
//!   which is what the AWS SDK model publishes for this service) reaches the same
//!   generated operation as one using the bare service shape name. See the method.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. EDITED HERE: see `validation`.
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

/// How this service words a request the framework refused before any handler ran.
pub(crate) mod validation;

/// Every operation served so that a constraint clause quotes the value the request carried,
/// which the wording seam above cannot restore.
mod submitted_values;

/// The modelled expression this service's validator holds a member to over the WHOLE value,
/// applied to the requests of the operations that can carry one — and the clause such a
/// refusal states about a collection's elements. Read from the per-operation layer, the one
/// place the request is still in hand.
mod applied_patterns;

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-codestarconnections-codestar-connections-20191201` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The same operations, each served behind the wrapper that restores the value a
    /// constraint clause quotes ([`submitted_values`]). Keyed by the routing key the
    /// generated table is keyed by, so a request reaches the operation that table would.
    submitted_values: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let submitted_values = submitted_values::operations(&engine);
        Self {
            entry: crate::ServiceDefinition::new(engine),
            submitted_values,
        }
    }

    /// This service's model shape id, as the generated identity states it
    /// (`com.amazonaws.codestarconnections#CodeStar_connections_20191201`), whose LOCAL
    /// name is the last segment of every `X-Amz-Target` prefix a client writes for it.
    /// Read off the model rather than written out, so it cannot drift from it.
    fn shape_id(&self) -> &str {
        self.entry.identity().shape_id()
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl Service for EmulatedService<::engine::InMemoryEngine> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service's signing name is its own, so the claim rule is the framework's
        // default plus ONE disjunct for the dotted target below — deliberately NOT
        // `service_common::claims_request`, which is the rule for a SHARED signing name:
        // that one opens with `routes_to` (the resolved routing key must equal the
        // signing name) and only then consults the target, so it cannot claim the very
        // requests this seam exists for — an unsigned, un-hosted call whose resolved key
        // is the namespace label `com`. Its path conjunct is likewise for separating
        // peers that share a name, and this endpoint has no peers to be separated from.
        //
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        if smithy_server_runtime::resolve_route_key(parts)
            .is_some_and(|key| key == self.entry.identity().signing_name())
        {
            return true;
        }
        // A request that carries no SigV4 credential scope is routed by its
        // `X-Amz-Target` before its `Host`, and the framework reads that signal as the
        // segment before the FIRST dot — which, for this service's dotted target prefix,
        // is a namespace label (`com`) that names no service, so such a request would
        // reach nobody. The target still names THIS service, read by the same rule the
        // operation below is read by: `service_common::rpc_target`, this emulator's one
        // statement of the target rule (the service is the last segment of the prefix,
        // the operation the segment after it). A target naming another service is still
        // not claimed, signed or not.
        service_common::rpc_target::target_operation_of(&parts.headers, self.shape_id())
            .is_some()
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // This service's awsJson1_0 RPC target prefix is the fully qualified Coral
        // service name, which carries dots of its own, so an SDK sends
        // `x-amz-target: com.amazonaws.codestar.connections.CodeStar_connections_20191201.<Operation>`.
        // The framework resolves an awsJson routing key as everything after the FIRST
        // dot of that header, which for a DOTTED prefix is
        // `amazonaws.codestar.connections.CodeStar_connections_20191201.<Operation>` — a
        // key no modeled operation is wired under, so every such request is refused as
        // an unknown operation (HTTP 501 `NotImplemented`) before any handler runs.
        //
        // An RPC target names its operation in the segment after the LAST dot, whatever
        // the prefix in front of it, so that is the segment resolved here; it is the
        // same answer for the short prefix (`CodeStar_connections_20191201.<Operation>`)
        // the in-process tests use, so one rule serves both forms. A target whose final
        // segment names no modeled operation, or whose prefix names another service,
        // resolves to `None` and is left to the generated routing table, which renders
        // the protocol's own routing failure.
        //
        // The rule is protocol-general rather than service-specific, so it is stated
        // ONCE, in `service_common::rpc_target`, and read from there by every service in
        // this emulator whose published prefix carries dots. It belongs further down
        // still — in the framework's own `routing_key_from_x_amz_target` — but `vendor/`
        // is read-only here, so this seam is where the emulator can hold it. (This is
        // the service-wide change the open issue
        // `…-implemented-connection-operations-answer-501-notimplemented-instead-of.md`
        // names: every operation of this crate was unreachable without it, `ListHosts`
        // included.)
        let operation = service_common::rpc_target::requested_operation(req, self.shape_id())?;
        // The operation is served behind the wrapper that restores the value a constraint
        // clause quotes ([`submitted_values`]), because this seam is handed the violations
        // alone — see that module. The wrapper serves the generated operation for every
        // request it does not refuse, so this changes nothing a handler answers; an operation
        // the wrapper does not hold falls back to the generated table rather than to nothing.
        self.submitted_values
            .get(operation)
            .or_else(|| self.entry.routing_table().get(operation))
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Three things are this service's — the expression a connection-ARN
        // member advertises, the sentence an unusable pagination cursor is refused with, and
        // the order an enumerated type's values are restated in; every other clause, and the
        // envelope the clauses sit in, stay the framework's ([`validation::refused`], the one
        // formatter every operation's boundary refusal reaches, so no operation can word this
        // its own way).
        validation::refused(refusal)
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

#[cfg(test)]
mod tests {
    //! The one thing about the wiring above that no wire test can see: that the
    //! hand-maintained list in [`submitted_values`] is the WHOLE surface.

    use super::*;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-codestarconnections-codestar-connections-20191201.json"
    );

    /// RULE over the whole surface: every operation the MODEL declares is served behind the
    /// quoted-refusals wrapper ([`submitted_values`]), under the same key the generated
    /// routing table is keyed by.
    ///
    /// The names come from the model rather than from a second hand-written list, so an
    /// operation added to the model and not to that one fails here — instead of silently
    /// falling back to the generated table, where its refusals would quote the framework's
    /// elision of a value — and a key spelled differently from the generated table's fails
    /// here rather than silently never being reached by `override_operation`.
    #[test]
    fn every_modelled_operation_is_served_with_its_submitted_values() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert!(
            operations.len() > 10,
            "case the model's surface: expected this service's operations, got {operations:?}"
        );

        let service = EmulatedService::new(Arc::new(::engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape name; \
                 this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.submitted_values.get(operation).is_some(),
                "case {operation}: every modelled operation is served behind the \
                 quoted-refusals wrapper; this one is missing from the list in \
                 `submitted_values`, so a constraint refusal of it would quote the \
                 framework's elision of a value instead of the value the caller submitted"
            );
        }
    }
}
