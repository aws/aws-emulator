// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-personalize-amazonpersonalize` service: how it claims requests and how it words the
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
//! ## How this service states a request refused before a handler ran
//!
//! In the envelope AWS states a constraint refusal in — `N validation error(s) detected: `
//! over one clause per broken constraint — with the arms of that sentence this service
//! words differently from the framework: a value outside a member's `@pattern` is stated
//! against the input position and the expression ALONE, and the expression is quoted the
//! way the service publishes it rather than as the model writes it; a value outside a
//! member's `@range` is stated against the member path and the bound alone, reflecting the
//! number back no more than the first arm reflects the string; a value outside the SET an
//! enumerated member admits is stated against the member path and that set alone, so the
//! choices are named and the value that was not one of them is not; and a member the request
//! did not carry at all is stated against the member path and the requirement alone, with no
//! token standing in for a value that was never sent. [`withholds_value`] holds that half of
//! all four and the shared renderer holds the rest, so the words cannot drift per crate.

use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service, Violation,
    ViolationKind,
};
use std::sync::Arc;

/// This front door's AUDIT leg, in `service/management_events.rs`: every call this service
/// serves — served and refused alike — is a management event of Amazon Personalize, recorded
/// in the account's event history where CloudTrail's `LookupEvents` reads it and published
/// from that record onto the account's default event bus. It is wired in where the entry is
/// built below, so every request that resolves a modelled operation is served through it.
pub mod management_events;

/// Whether the clause stating `violation` withholds the value half — `Value at '<member>'
/// …` instead of `Value '<submitted>' at '<member>' …`.
///
/// True for an EXPRESSION violation (`@pattern`), whatever member carries it: this
/// service's constraint sentence for that class names the input position and the
/// expression alone and reflects nothing of the value back. True as well for a NUMERIC
/// bound violation — a value outside the `@range` its member's shape declares, either end
/// of it — whose sentence names the member path and the bound alone: `Value at '<member
/// path>' failed to satisfy constraint: Member must have value greater than or equal to
/// <min>`. The decision is the CONSTRAINT CLASS's and not the member's, because the same
/// member states its value for one requirement and withholds it for another.
///
/// True as well for a value outside the SET an enumerated member's shape admits, whatever
/// member of whatever operation carries it and however deep in the request it sits: that
/// clause names the member path and the modelled value set alone — `Value at '<member
/// path>' failed to satisfy constraint: Member must satisfy enum value set: [<the shape's
/// values>]` — so the set the request had to choose from is stated and the value it chose
/// instead is not.
///
/// True, finally, for a member the request did not carry at all: there IS no submitted
/// value to state, so the clause names the member path and the requirement alone —
/// `Value at '<member path>' failed to satisfy constraint: Member must not be null` —
/// rather than the framework's stand-in `null`, whatever member of whatever operation was
/// absent and however deep in the request it sits.
///
/// Every other class keeps the clause the framework builds, which opens
/// `Value '<submitted>' at …`, so a string refused for its `@length` still echoes what the
/// caller sent.
fn withholds_value(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::Pattern(_)
            | ViolationKind::MinValue(_)
            | ViolationKind::MaxValue(_)
            | ViolationKind::EnumValue(_)
            | ViolationKind::MissingRequiredMember
    )
}

/// The service key `::emulator_server::service_from_target` reads out of the
/// `X-Amz-Target` header this service's awsJson1_1 operations carry: that reader takes
/// the segment before the `.`, strips any `_<version>` suffix and lower-cases it, so
/// `AmazonPersonalize.<OperationName>` (`OPERATIONS.md`, "Request routing")
/// normalises to this key — while the two Personalize data-plane services that share
/// this signing name send no `X-Amz-Target` at all.
const TARGET_SERVICE_KEY: &str = "amazonpersonalize";

/// The `com-amazonaws-personalize-amazonpersonalize` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, behind the AUDIT wrapper: identity, protocol and every
    /// framework-level error renderer are the generated ones untouched, and the routing table
    /// is the audited one, whose keys are the same modelled operation names
    /// ([`management_events`]) — so every layer that resolves an operation for a request
    /// reaches the audited operation.
    entry: management_events::AuditedDefinition<crate::ServiceDefinition<Eng>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            // Every modelled operation is served through this service's own management-event
            // recorder (see [`management_events`]), so each call it serves is recorded in the
            // account's event history and published from that record onto the default bus.
            entry: management_events::AuditedDefinition::new(
                crate::ServiceDefinition::new(Arc::clone(&engine)),
                management_events::audited_table(&engine),
            ),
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
        // THREE services sit behind ONE SigV4 signing name `personalize`: this control
        // plane (endpoint `personalize`), Amazon Personalize Runtime (endpoint
        // `personalize-runtime`) and Amazon Personalize Events (endpoint
        // `personalize-events`). No Smithy trait expresses that, and the router's
        // routing key comes from the SigV4 credential scope first, so matching on the
        // signing name ALONE makes all three claim every Personalize-signed request —
        // which the router answers `500 AmbiguousService` for, so NONE of the three is
        // reachable.
        //
        // This service is awsJson1_1: every operation posts to `/` and names itself in
        // `X-Amz-Target` (`AmazonPersonalize.<Operation>`), so that prefix is the
        // discriminator here — the same rule DynamoDB uses against DynamoDB Streams.
        // Its two restJson1 siblings carry no target header and claim their own URI
        // path spaces instead, so each family member claims only its own requests.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) if key == self.entry.identity().signing_name() => {
                ::emulator_server::service_from_target(&parts.headers).as_deref()
                    == Some(TARGET_SERVICE_KEY)
            }
            _ => false,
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
        // Four classes of this service's constraint sentence drop the value half the
        // framework writes in front of the member path. A `@pattern` violation is
        // stated against the input position and the expression alone, with no
        // `'<submitted>'` clause after `Value`, and the expression is quoted as the
        // service publishes it — without the `^`/`$` pair a model writes around a
        // whole-value match, which is how Smithy turns a find into a full match rather
        // than part of the expression itself. A NUMERIC bound violation — a member
        // outside its modelled `@range` — is stated the same way, against the member
        // path and the bound alone: `Value at '<member path>' failed to satisfy
        // constraint: Member must have value greater than or equal to <min>`. A value outside
        // the value SET an enumerated member's shape declares is stated the same way too,
        // against the member path and that set: `Value at '<member path>' failed to satisfy
        // constraint: Member must satisfy enum value set: [<the shape's values>]`, which names
        // what the request had to choose from without repeating what it chose. And a member
        // the request carried no value for at all is stated the same way, because there is
        // no submitted value to state: `Value at '<member path>' failed to satisfy
        // constraint: Member must not be null`, with nothing standing in for the value that
        // never arrived. The CHECK still runs the model's required members, pattern and
        // bounds as written, and the value set of every enumerated member; only the quoting
        // changes.
        //
        // Every rendering, the envelope, the member paths and every other
        // requirement are the shared renderer's
        // (`service_common::validation_message`), so no service of this family can
        // word one of them its own way, and the code it carries is the boundary's
        // own `ValidationException` (HTTP 400) — what the framework already
        // answered, so nothing a client branches on changes.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure, and nothing about it is this service's to word.
        ::service_common::validation_message::aws_validation_refusal_withholding_violations(
            refusal,
            withholds_value,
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
