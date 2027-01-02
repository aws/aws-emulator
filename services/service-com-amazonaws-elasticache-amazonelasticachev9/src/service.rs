// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-elasticache-amazonelasticachev9` service: how it claims requests and how it words the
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
//! Three of those seams are taken here. Two are for the reason named in
//! [`query_error_envelope`]: an awsQuery error response carries a `<RequestId>` element
//! in its `<ErrorResponse>` envelope, which the framework's renderers omit.
//! `override_operation` wraps the operation the routing table names, so the element
//! reaches a handler-returned error, the scaffold's 501 and a refusal raised while
//! serving it, and the [`ElastiCacheDefinition`] this file hands back from `definition`
//! adds it to a routing failure, a transport failure and a pre-dispatch refusal.
//! Everything else about those paths — status, `<Type>`, `<Code>`, `<Message>` — stays
//! with the framework. That same operation wrapper is also where the work that belongs to
//! no single operation is done: the notifications this call's cluster events owe their
//! clusters' Amazon SNS topics are published once the response has been rendered.
//!
//! The third is `override_protocol`, for two readings of the wire that belong to the
//! PROTOCOL rather than to any operation: the text a boolean member is carried as, and the
//! sentence text outside that member's lexical space is refused with (see [`xsd_boolean`]);
//! and the decimal text a floating-point member of a success body is written as (see
//! [`decimal_doubles`]).
//!
//! # How this service words five of its refusals
//!
//! Five refusals are worded by more than one handler, and the words are the whole
//! difference a client sees, so each is stated once beside this file rather than in the
//! handlers that answer it:
//!
//! * [`cache_parameter_group_not_found`] — the first of the two sibling templates the
//!   service answers a `CacheParameterGroupNotFoundFault` with, for the operations that
//!   address a named group's own parameters.
//! * [`access_string_categories`] — which of its two refusals an `AccessString` gets: a
//!   rule list naming a command category the engine does not publish is diagnosed as that,
//!   and only an input that is not rule-list syntax keeps the generic sentence.
//! * [`refusal_messages`] — the sentence a change that needs an ACTIVE user group is
//!   refused with while the group carries another status, which four handlers answer.
//! * [`identifier_length_rules`] — the length bound a handler states for the identifier it
//!   is about to resolve, applied BEFORE the lookup, so an identifier no resource of this
//!   service could carry is refused as the bad parameter it is.
//! * [`replication_group_not_found`] — the second of the two templates the service answers
//!   a `ReplicationGroupNotFoundFault` with, for the two operations that take it.
//! * [`absent_parameter`] — the code and the sentence a request that omits a parameter the
//!   model requires is refused with, which belongs to no handler at all: the framework
//!   refuses it before one runs.
//! * [`enum_value`] — the code and the sentence a value outside a modelled enum is refused
//!   with, per member, which the framework also decides before a handler runs; the sentence
//!   for an event source type is [`event_source_type`]'s.
//! * [`pattern_value`] — the code and the sentence a value outside a member's modelled
//!   `@pattern` is refused with, per member, which the framework likewise decides before a
//!   handler runs.
//! * [`length_value`] — the code and the sentence a value outside a member's modelled
//!   `@length` is refused with, per member and per end of the bound, which the framework
//!   decides before a handler runs as well; the member each table is keyed by is read one way
//!   for all three ([`member_path`]).
//! * [`batch_update_targets`] — the number of resources one update-action call may name, which
//!   is a bound over the two id lists TOGETHER and so belongs to no single member: the three
//!   operations taking them keep those members off the boundary walk and ask this module
//!   instead.
//! * [`parameter_combination`] — the filters an operation serves only together with another
//!   parameter, refused as the incompatible set they are BEFORE any member's value is read,
//!   which is why no handler can decide them.
//!
//! # The AUDIT leg of this front door
//!
//! Every call this service serves is also a management event of the account
//! ([`management_events`]): recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it, and published from that same record onto the account's default
//! EventBridge bus while a trail of the Region is logging management calls. It is a property of
//! SERVING a call and not of any one operation, so it hangs off the routing table the
//! definition below hands back rather than off any handler.
//!
//! # The gate ahead of every operation
//!
//! Whether IAM lets the caller perform the action it named is a fact of the CREDENTIAL the
//! request presented and of the policies in force at the instant of the call, not of the input
//! any one operation reads — so it is decided once, ahead of every operation, by
//! [`authorization`], and a request the documents in force do not allow is refused
//! `AccessDenied` before a handler reaches the store. It is asked at the same wrapper the
//! envelope element is added by ([`query_error_envelope::RequestIdEnvelopeOperation`]), so the
//! refusal travels in this service's own envelope like every other failure.
//!
//! # A request this endpoint's own front door answers
//!
//! The decision above is about a caller that WAS authenticated. A request this endpoint cannot
//! authenticate at all is answered a stage earlier, and two seams here carry that stage:
//!
//! * `can_handle` claims a request that arrives in this protocol's own wire form and names NO
//!   service — which is how a conforming client reaches this emulator, since it answers on an
//!   address rather than on any service's DNS name and a caller holding no credential sends no
//!   credential scope either (see [`::service_common::query_wire_form`]). Without that claim
//!   such a request is claimed only by this endpoint's wire-form peers, none of which names an
//!   operation for it, and the answer a client reads is the router's own cross-service envelope
//!   instead of this service's;
//! * the definition states the refusal in THIS service's vocabulary
//!   ([`authentication_refusal`]): the rule and the fixed sentences are the shared ones
//!   ([`::service_common::authentication_refusal`]) and only the codes are named here, so a
//!   request presenting no credential at all is refused the missing-credential class rather
//!   than the authorization denial a resolved principal gets.

pub mod absent_parameter;
pub mod access_string_categories;
pub mod authentication_refusal;
pub mod authorization;
pub mod batch_update_targets;
pub mod cache_parameter_group_not_found;
pub mod decimal_doubles;
pub mod enum_value;
pub mod event_source_type;
pub mod identifier_length_rules;
pub mod length_value;
pub mod management_events;
pub mod member_path;
pub mod parameter_combination;
pub mod pattern_value;
pub mod query_error_envelope;
pub mod refusal_messages;
pub mod replication_group_not_found;
pub mod xsd_boolean;

// The unit tests of the two seams above that are decided from a VIOLATION rather than from a
// request: which member one is at ([`member_path`], tested by `violation_member`) and what this
// service words for a filter list past its modelled maximum ([`length_value`], tested by
// `list_length`). They are compiled only for a test build, and the behaviour they pin is driven
// over the wire as well by this crate's refusal-wording suites.
#[cfg(test)]
mod list_length;
#[cfg(test)]
mod violation_member;

use decimal_doubles::DecimalDoubleQuery;
use query_error_envelope::{ElastiCacheDefinition, RequestIdEnvelopeOperation};
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, ServerHttpProtocol, Service,
};
use std::sync::Arc;

/// The version of this API, as every request of it names it in its `Version` parameter and as
/// the model declares it:
///
/// ```text
/// smithy_query(query="service_info",model_path="services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json")
/// ```
///
/// Read where a request claimed by the SHARED AWS Query wire form has to be attributed to one
/// API (`override_operation` and [`ElastiCacheDefinition::wire_protocol`]).
pub const API_VERSION: &str = "2015-02-02";

/// The `com-amazonaws-elasticache-amazonelasticachev9` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: ElastiCacheDefinition<Eng>,
    /// The envelope wrapper every routable request is served through. Held in a field,
    /// built once, because `override_operation` hands back a reference to it.
    envelope: RequestIdEnvelopeOperation<Eng>,
    /// The protocol this service serves a call through: the framework's `awsQuery`, reading a
    /// boolean member's text in the lexical space the Query wire carries one in (see
    /// [`xsd_boolean`]) and writing a floating-point member of a success body as the decimal
    /// AWS renders one as (see [`decimal_doubles`]). Held in a field, built once, because
    /// `override_protocol` hands back a reference to it.
    protocol: DecimalDoubleQuery,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // What this service answers for its replication groups' node names inside the account's
        // VPCs, recorded where the components that carry an in-VPC DNS query read it (see
        // [`crate::state::vpc_cache_node_names`]).
        crate::state::vpc_cache_node_names::register_as_the_vpc_cache_node_names(&*engine);
        Self {
            entry: ElastiCacheDefinition::new(Arc::clone(&engine)),
            envelope: RequestIdEnvelopeOperation::new(engine),
            protocol: decimal_doubles::protocol(),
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
    fn definition(&self) -> &dyn ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing name — and one
        // addressed to this service in the AWS Query API's own wire form by the signals that
        // protocol carries, which is how a client pointed at this emulator reaches it: the
        // emulator answers on an ADDRESS rather than on any service's DNS name, so the host
        // names no service, and a caller whose credential chain came up empty sends no
        // credential scope to name one by either. Such a request resolves to no routing key
        // at all, so the first claim is false for it and the request is left to this
        // endpoint's wire-form peers — none of which names an operation for it — which is how
        // a conforming unsigned call ends up answered in the router's own cross-service
        // envelope instead of this service's.
        //
        // The second claim is the tree's one reading of that wire form
        // ([`::service_common::query_wire_form::addresses_query_request`]): a `POST` of a
        // form-encoded body to the root path, with nothing in the request naming ANOTHER
        // service. It is not authentication and opens nothing — the router authenticates the
        // request it selected, so an unsigned call to an operation the model signs is still
        // refused; what changes is that THIS service's front door words that refusal, in its
        // own `awsQuery` envelope (see [`authentication_refusal`]).
        //
        // Claiming the shared form is not deciding, either: every query API arrives in it, so
        // the router keeps the claimants that name an operation for the request, and
        // `override_operation` below names one only when this model's own routing table serves
        // the body's `Action`.
        ::service_common::routes_to(parts, self.entry.identity().signing_name())
            || ::service_common::query_wire_form::addresses_query_request(
                parts,
                self.entry.identity().signing_name(),
                self.entry.identity().shape_id(),
            )
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Every request the generated routing table can serve is served through the
        // envelope wrapper, which delegates to that same table entry and then adds the
        // `<RequestId>` the awsQuery error envelope carries (see
        // [`query_error_envelope`]). The routing stays the model's: a request whose
        // `Action` names no modelled operation is declined here, so the framework answers
        // it as the unroutable request it is — through the definition above, which adds
        // the element to that answer too.
        //
        // A request the SHARED wire form alone claimed (see `can_handle`) is declined when it
        // states another AWS Query API: this endpoint publishes four action names Amazon EC2
        // publishes too, so the `Action` alone does not say whose request it is, and the
        // `Version` every request of either API carries does
        // ([`::service_common::query_wire_form::states_another_query_api`], the one reading
        // every claimant of that form applies). Without it two services name an operation for
        // one request and the router answers neither.
        if ::service_common::query_wire_form::states_another_query_api(
            req,
            self.entry.identity().signing_name(),
            API_VERSION,
        ) {
            return None;
        }
        self.entry.routes(req).then_some(&self.envelope as _)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. Four are this service's own: an ABSENT parameter,
        // worded as [`absent_parameter`] states it, a value outside a member's
        // modelled `@length`, worded as [`length_value`] states it per member and
        // per end of the bound, a value outside a modelled enum, worded as
        // [`enum_value`] states it per member, and a value outside a member's
        // modelled `@pattern`, worded as [`pattern_value`] states it per member —
        // each as the fault class ElastiCache calls it, which for a user-id list
        // naming nothing at all is the combination across the two members that
        // carry one. Every other refusal keeps the framework's wording, which
        // already names the value and the constraint it failed.
        //
        // The order is the order the service answers them in: HOW MANY values a
        // member carries is judged before WHAT they are, because a request that
        // sends a filter more values than it takes is asking for something the
        // operation does not serve whatever those values are; and the form of a
        // value after its presence, because an element that is the empty string
        // misses its member's `@length` minimum as well and what the service
        // states for it is that no value was given.
        absent_parameter::absent_parameter_refusal(refusal)
            .or_else(|| length_value::length_value_refusal(refusal))
            .or_else(|| enum_value::enum_value_refusal(refusal))
            .or_else(|| pattern_value::pattern_value_refusal(refusal))
    }

    fn override_protocol(&self) -> Option<&dyn ServerHttpProtocol> {
        // The two things this service carries differently from the framework's own `awsQuery`
        // codec. Reading: the TEXT of a boolean member, whose lexical space on this wire is
        // wider than the two words that codec reads, and whose refusal is the protocol layer's
        // own fixed sentence rather than a reader's report of the value it was handed (see
        // [`xsd_boolean`]). Writing: a floating-point member of a success body, rendered as the
        // decimal with a fractional part AWS renders a `double` as, which that codec's writer
        // drops for a whole value (see [`decimal_doubles`]). Everything else about the protocol
        // — routing, both envelopes, every other member's reading and writing — is the
        // framework's unchanged.
        Some(&self.protocol)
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
