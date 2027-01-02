// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-backupexternal-backupexternal` service: how it claims requests and how it words the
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

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service,
};
use std::sync::Arc;

mod refusal_wording;

/// Every INPUT shape of this service, as the generated schema statics.
///
/// What they are read for: a constraint broken by the ELEMENTS of a collection member is
/// stated at that member with the element shape's WHOLE declared constraint set, and that
/// set is a property of the model rather than of the request — a refusal carries only the
/// constraints a value actually broke. Codegen attaches a collection member's element
/// constraints to that member's schema, so the sets are read off these shapes.
///
/// ALL of them, not the ones one refusal happens to name: the rule holds for every
/// constrained collection of every operation. `grep -h 'const INPUT_SCHEMA' src/ops/*.rs`
/// names exactly these statics.
const INPUT_SCHEMAS: &[&::aws_smithy_schema::Schema] = &[
    crate::ops::types::ASSOCIATE_DISK_INPUT_SCHEMA,
    crate::ops::types::CREATE_APPLIANCE_INPUT_SCHEMA,
    crate::ops::types::CREATE_RESOURCE_PROVIDER_INPUT_SCHEMA,
    crate::ops::types::DELETE_APPLIANCE_INPUT_SCHEMA,
    crate::ops::types::DELETE_NODE_INPUT_SCHEMA,
    crate::ops::types::DELETE_RESOURCE_PROVIDER_INPUT_SCHEMA,
    crate::ops::types::DELETE_RESOURCE_TARGET_INPUT_SCHEMA,
    crate::ops::types::GET_ACTIVATION_CREDENTIALS_INPUT_SCHEMA,
    crate::ops::types::GET_AGENT_DOWNLOAD_INPUT_SCHEMA,
    crate::ops::types::GET_AGENT_UPGRADE_SETTINGS_INPUT_SCHEMA,
    crate::ops::types::GET_APPLIANCE_INPUT_SCHEMA,
    crate::ops::types::GET_APPLIANCE_SIZING_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::GET_NODE_INPUT_SCHEMA,
    crate::ops::types::GET_RESOURCE_PROVIDER_INPUT_SCHEMA,
    crate::ops::types::GET_RESOURCE_TARGET_INPUT_SCHEMA,
    crate::ops::types::LIST_APPLIANCES_INPUT_SCHEMA,
    crate::ops::types::LIST_DISKS_INPUT_SCHEMA,
    crate::ops::types::LIST_NODES_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOURCE_PROVIDERS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOURCE_TARGETS_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_INPUT_SCHEMA,
    crate::ops::types::PUT_AGENT_UPGRADE_SETTINGS_INPUT_SCHEMA,
    crate::ops::types::START_RESOURCE_PROVIDER_AGENT_UPGRADE_INPUT_SCHEMA,
    crate::ops::types::START_RESOURCE_PROVIDER_MIGRATION_INPUT_SCHEMA,
    crate::ops::types::START_RESOURCE_PROVIDER_SYNC_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_APPLIANCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RESOURCE_PROVIDER_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RESOURCE_TARGET_INPUT_SCHEMA,
    crate::ops::types::VERIFY_NODES_INPUT_SCHEMA,
];

/// The `com-amazonaws-backupexternal-backupexternal` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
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
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        let _ = req;
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // RULE: this service states a constraint violation in AWS's own envelope — `400`
        // `ValidationException`, `N validation error(s) detected: <clause>` — with the
        // offending VALUE left out of every clause: `Value at '<member>' failed to satisfy
        // constraint: <requirement>`. The member path and the requirement stay the
        // framework's, so nothing about them can drift, and a `@pattern` requirement is
        // quoted the way AWS quotes one, without the pair that anchors a whole-value
        // expression (`service_common::validation::unanchored`) — the check itself still
        // applies the model's expression as written.
        //
        // A member the request left out carries no value to leave out either, so its clause
        // states none: `Value at '<member>' failed to satisfy constraint: Member must not be
        // null`, where the framework writes the word `null` in the place a value would go —
        // which a reader taking what follows `Value ` as the offending value reads as a value
        // the caller never sent.
        //
        // The value is dropped for every CLASS and every member, which is why the decision is
        // not keyed to a member path.
        // One value this matters about beyond the wording: `ClientToken` is the caller's own
        // identifier for its request, and a refusal that echoed it would put it in an error
        // body.
        //
        // Two ORDERS are this service's as well, and are decided on the violations before the
        // envelope is rendered ([`refusal_wording::as_this_service_states`]): the clauses of
        // one member run its `@length` CEILING first, then its `@pattern`, then its `@length`
        // floor and everything else; and an enumerated type's value set is listed in the order
        // the front door's own table over those values is walked rather than in the order the
        // generated schema presents them in.
        //
        // A constraint broken by the ELEMENTS of a collection is stated at that MEMBER, with
        // every requirement the element shape declares nested inside
        // `Member must satisfy constraint: [ … ]` ([`INPUT_SCHEMAS`] is where those sets are
        // read off), rather than at the one element that offended: a caller is told what every
        // element of the member has to satisfy, so two offending elements — and two broken
        // requirements of one element — are ONE validation error about one member. That is the
        // same grouping the walk already reports a MAP's keys with.
        //
        // A constraint broken by one of a MAP's VALUES is grouped the same way, at the map
        // member and with the VALUE shape's whole declared set
        // (`service_common::validation_message::map_value_set_clause`), rather than at the one
        // entry that offended: one offending map is one validation error, whichever of its
        // entries broke the requirement and however many of them did.
        //
        // Both halves are the shared home's
        // (`service_common::validation_message::aws_validation_refusal_over_collections_quoting_withholding_violations`),
        // so neither the envelope, the member paths, the requirements nor the error code can
        // drift from the other services answering this wording.
        ::service_common::validation_message::aws_validation_refusal_over_collections_quoting_withholding_violations(
            &refusal_wording::as_this_service_states(refusal),
            INPUT_SCHEMAS,
            ::service_common::validation::unanchored,
            |_| None,
            |_| true,
            |path| {
                ::service_common::validation_message::map_value_set_clause(
                    path,
                    INPUT_SCHEMAS,
                    ::service_common::validation::unanchored,
                )
            },
        )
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
