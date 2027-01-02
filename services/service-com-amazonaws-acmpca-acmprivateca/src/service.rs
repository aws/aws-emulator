// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-acmpca-acmprivateca` service: how it claims requests and how it words the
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
//! # Every call this front door serves is audited
//!
//! A control-plane call of an account is a management event, so each operation is served
//! through the audit recorder ([`management_events`]) and the call is recorded in the
//! account's event history, where CloudTrail's `LookupEvents` reports it — a refused call as
//! well as an accepted one. That is wired where the operations are built
//! ([`management_events::audited_table`]), which is the routing table this service's definition
//! answers with, so no request can be served by a path that records nothing.
//!
//! # Naming the request a response answers
//!
//! Every response this front door sends names the request it answered, in the response header
//! AWS reports that id in (`x-amzn-RequestId`) — a success, a modelled error and a refusal
//! alike, each under a freshly minted id of its own. It is a property of the RESPONSE and not
//! of any modelled shape: no output or error shape of this model declares it, so no handler can
//! set it, and the framework's awsJson and CBOR renderers do not write it. A client reads it as
//! the id of the call it made, which is what lets that call be named in a support case or
//! joined to the audit record of it — the record carries that same value as its `requestID`.
//!
//! That rule is not stated here: `service_common` owns it for every emulated service, and this
//! file only chooses the report this service's protocols take (the header alone — neither
//! `awsJson1_1` nor `rpcv2Cbor` has an envelope element for the id, and this service's error
//! bodies carry no member for it) and wires it at the two layers every response passes through:
//!
//! * the audit recorder each operation is served behind, which names the request on whatever
//!   that operation answered — a success, a modelled error, the scaffold's 501 — and records
//!   that same id;
//! * [`RequestIdEnvelopeDefinition::header_only`], the definition wrapper [`Service::definition`]
//!   hands back, which covers a response NO operation produced: a request refused before any
//!   handler ran, a routing failure, a transport failure detected up front, and a pre-dispatch
//!   authentication refusal.
//!
//! Nothing else about a response changes: the status, the other headers and every byte of the
//! body stay as the renderer wrote them.

use service_common::audited_operation::AuditedDefinition;
use service_common::query_error_envelope::RequestIdEnvelopeDefinition;
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service, Violation,
    ViolationKind,
};
use std::sync::Arc;

mod clause_order;

/// What the layer that READS an `rpcv2Cbor` request refuses, and how.
pub mod cbor_protocol_refusal;

/// The record CloudTrail reports for every call this front door serves.
pub mod management_events;

/// The `com-amazonaws-acmpca-acmprivateca` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, routing through this service's AUDITED operations and with its
    /// framework-level error renderers wrapped so a response NO operation produced still names
    /// the request it answers (see the module docs).
    entry: RequestIdEnvelopeDefinition<AuditedDefinition<crate::ServiceDefinition<Eng>>>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // Every operation of this service is served through the audited table, so the record a
        // call leaves is the same for all 29 of them (see [`management_events::audited_table`]).
        let audited = management_events::audited_table(&engine);
        Self {
            entry: RequestIdEnvelopeDefinition::header_only(AuditedDefinition::new(
                crate::ServiceDefinition::new(engine),
                audited,
            )),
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
        // The router reads it through this one accessor. Do not edit the entry: what is handed
        // back is the shared `RequestIdEnvelopeDefinition` over the shared `AuditedDefinition`,
        // which reads identity and protocol straight off that entry, routes through this
        // service's audited operations, and names the request on the answers no operation
        // produced (see the module docs).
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
        // Nothing to re-route: the routing table this service's definition answers with is the
        // AUDITED one ([`management_events::audited_table`]), whose keys are the modelled
        // operation names the generated table's are and whose operations are this service's own,
        // each one recorded. So the router resolves every request through that table and a key
        // the model does not name stays its routing failure.
        let _ = req;
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. A value outside a constraint the MODEL declares is
        // refused here, ahead of any handler, with HTTP 400 and the error code
        // `ValidationException` — the same code the framework picks, kept
        // deliberately: the refusal is the request-validation layer's, not one of
        // this service's own modelled failures (`InvalidArgsException`,
        // `InvalidArnException`), which its handlers answer for a request whose
        // values are well formed but cannot be served. Only the MESSAGE is this
        // service's own ([`constraint_message`]).
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: "ValidationException".to_string(),
                message: constraint_message(violations),
            }),
            // Authentication is the emulator's to answer, not this service's.
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501) through the shared
        // `RequestIdEnvelopeDefinition`, which names the request that failure answers. Return
        // `Some(resp)` to word that routing failure in your own envelope instead.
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

/// Where a clause states the requirement a value failed, which is also the one place the
/// framework's own clause can be split at to read that requirement back off it.
const CONSTRAINT_PREAMBLE: &str = " failed to satisfy constraint: ";

/// The message a constraint refusal of this service carries: one clause per value that
/// failed, each naming the member path and the requirement it failed.
///
/// What the clauses say is not the value that failed: a refusal names the MEMBER and the
/// bound, never the submitted value, so nothing a caller sent is reflected back in the
/// diagnostic (a member whose value is sensitive is refused like any other).
///
/// WHICH layer refuses the value decides how the message is stated, and the two layers are
/// not interleaved:
///
/// * the request-validation stage judges every member against the constraint the model
///   declares for it, and states its findings under the count of how many values failed, so
///   a caller learns that a second bad member is being reported even when it parses only the
///   first clause;
/// * a member whose admissible values this service FILTERS is not one the stage can judge —
///   the model declares the whole set, this front door offers a subset — so that value is
///   refused one layer deeper, by the service's own check, which states its single clause in
///   its own words rather than under a count the stage did not reach.
///
/// A request that fails both is refused by the stage: the service's check runs only on a
/// request the stage passed, so what the stage found is the whole of what is stated.
///
/// The ORDER the clauses about one member are stated in is [`clause_order`]'s, the one place
/// this crate states it: the bounds on a value's length ahead of the expression it had to
/// match.
fn constraint_message(violations: &[Violation]) -> String {
    let (stage, service): (Vec<&Violation>, Vec<&Violation>) =
        clause_order::in_stated_clause_order(violations)
            .into_iter()
            .partition(|violation| !service_filtered(violation));
    if stage.is_empty() && !service.is_empty() {
        return service
            .iter()
            .map(|violation| clause(violation))
            .collect::<Vec<String>>()
            .join("; ");
    }
    let clauses: Vec<String> = stage.iter().map(|violation| clause(violation)).collect();
    stated_refusal(&clauses)
}

/// Whether `violation` is one only this service's own check sees: a value outside an
/// enumerated type whose admissible values this front door filters.
///
/// The filtering is what identifies the type, and it is read off the type's own declared
/// values rather than off the member or the operation carrying it: a member targeting a type
/// every declared value of which is offered is judged by the request-validation stage, at
/// any depth of any request.
fn service_filtered(violation: &Violation) -> bool {
    match &violation.kind {
        ViolationKind::EnumValue(allowed) => allowed
            .iter()
            .any(|value| UNOFFERED_VALUES.contains(&value.as_str())),
        _ => false,
    }
}

/// The count envelope a refusal of the request-validation stage is stated under, over the
/// clauses of one refusal.
///
/// The ONE place the envelope is written, so a clause this service applies by hand — a rule
/// the model cannot express, which the validating walk therefore never sees
/// ([`missing_member_refusal`]) — is stated under the same count as a clause the walk
/// produced.
fn stated_refusal(clauses: &[String]) -> String {
    if clauses.is_empty() {
        return "invalid request".to_string();
    }
    let errors = if clauses.len() == 1 { "error" } else { "errors" };
    format!(
        "{} validation {errors} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// What the request-validation stage answers for a member this service requires that the
/// request carried no value for: the member's wire name and the requirement it failed,
/// under the count envelope above.
///
/// A member whose necessity depends on ANOTHER member's value — the bucket an enabled CRL
/// configuration is published to — is not `@required` in the model, so the validating walk
/// cannot see it missing; the rule is still the request-validation stage's rather than one
/// of this service's semantic argument faults, so it is worded here, beside the clauses the
/// walk produces, and answered with the same status and error code.
///
/// `member` is the member's WIRE name, which is what a caller repairing the request looks
/// for in its own payload.
pub fn missing_member_refusal(member: &str) -> String {
    stated_refusal(&[format!(
        "Value null or empty at '{member}'{CONSTRAINT_PREAMBLE}Member must not be null or \
         empty."
    )])
}

/// What the request-validation stage answers for a member whose value is outside the shape
/// this service publishes for it: the member's wire name and the expression the value must
/// match, under the count envelope above.
///
/// A member whose shape the PINNED model does not declare — the certificate body of
/// `ImportCertificateAuthorityCertificate`, which the model constrains only by length while
/// the front door publishes an expression for it
/// ([`crate::state::CERTIFICATE_PEM_PATTERN`]) — is not one the validating walk can judge,
/// so the clause is worded here, beside the clauses the walk produces, and answered with
/// the same status and error code. A recorded refusal of such a member closes the quoted
/// expression with a full stop, which the walk's own clauses do not carry, so the stop is
/// written here rather than in [`stated_refusal`].
///
/// `member` is the member's WIRE name and `pattern` the expression as it is published,
/// unanchored, exactly as [`clause`] quotes a declared one.
pub fn pattern_refusal(member: &str, pattern: &str) -> String {
    stated_refusal(&[format!(
        "Value at '{member}'{CONSTRAINT_PREAMBLE}Member must satisfy regular expression \
         pattern: {pattern}."
    )])
}

/// The values this service's front door does NOT offer, though the model declares them.
///
/// The model is this service's whole surface across every partition it is deployed in, while
/// a front door advertises the subset it offers — so a set this service STATES lists the
/// values it offers and not the ones it does not: `SM2` is a key algorithm the model declares
/// and this front door does not advertise. The list is also what tells an enumerated type
/// this service filters the values of from one it does not ([`service_filtered`]).
pub const UNOFFERED_VALUES: &[&str] = &["SM2"];

/// The admissible set this service states for an enumerated type, as the values it lists
/// in the order it lists them.
///
/// Where the set comes from is what decides the order, so one rule covers both kinds of
/// type:
///
/// * a type this front door offers EVERY declared value of is stated from the value set
///   itself, walked the way that set's own hash table is ([`stated_value_set`]);
/// * a type it offers only SOME of the declared values of is stated from the list it
///   filtered them into, which holds no value it does not offer and keeps the order the
///   values were filtered in — the order the model declares them.
///
/// `allowed` is the type's declared values in declaration order, as the validating walk
/// hands them over, so both renderings are built from the model and neither can drift from
/// the type it describes.
fn admissible_set(allowed: &[String]) -> Vec<&str> {
    let offered: Vec<&str> = allowed
        .iter()
        .map(String::as_str)
        .filter(|value| !UNOFFERED_VALUES.contains(value))
        .collect();
    if offered.len() == allowed.len() {
        return stated_value_set(allowed);
    }
    offered
}

/// How wide the table an enumerated type's admissible values are held in is, and so the
/// modulus a value's bucket is taken at.
const VALUE_SET_BUCKETS: u32 = 32;

/// The order an enumerated type's admissible set is STATED in: the order the set's own
/// hash table is walked in, which is each value's bucket ascending and — where two values
/// share a bucket — the reverse of the order the model declares them in, the
/// later-declared value ahead of the earlier one.
///
/// The order belongs to the enumerated TYPE rather than to a member or an operation
/// carrying it, and it is computed from the values themselves: one type is stated the same
/// way under every member that targets it, at any depth of the request, and a type the
/// model gains is stated without anything being added here.
fn stated_value_set(allowed: &[String]) -> Vec<&str> {
    // Declaration order reversed FIRST, so the stable sort below leaves two values of one
    // bucket in that reverse order.
    let mut stated: Vec<&str> = allowed.iter().rev().map(String::as_str).collect();
    stated.sort_by_key(|value| value_bucket(value));
    stated
}

/// Which bucket of the table `value` sits in: its 31-based string hash — the hash so far
/// multiplied by 31 plus the next UTF-16 code unit, wrapping at 32 bits — reduced to the
/// table's width.
///
/// Two other crates in this tree model a hash-table walk of their own
/// (`services/service-com-amazonaws-schemas-schemas/src/ops/get_discovered_schema.rs`,
/// `services/service-com-amazonaws-cloudformation-cloudformation/src/state/template_validation.rs`),
/// each private to its own operation and each with the derivation ITS order needs: a hash
/// spread by its own high half, into a table whose width grows with the number of entries.
/// This service's walk is a different table — no spreading, a fixed width, and a bucket's
/// values stated in the reverse of the order they went in — and that derivation is what
/// reproduces the sets this service states, so it is taken here rather than borrowed from an
/// order that is not this one. The hash itself is the same four-line fold in all three: too
/// small to pull a crate in for, and not a digest, since it only decides a listing order
/// over model-declared values and reads nothing a caller sent.
fn value_bucket(value: &str) -> u32 {
    value.encode_utf16().fold(0u32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(u32::from(unit))
    }) % VALUE_SET_BUCKETS
}


/// One failed value's clause: the member path and the requirement that value failed.
///
/// The requirement is the framework's own sentence for the constraint, read back off the
/// clause it writes, so a constraint cannot be worded one way here and another there.
/// Three things about the clause are this service's: NO value is stated — neither one the
/// request sent nor a token standing in for one it did not, so a clause about an absent member
/// opens `Value at` with nothing between; a `@pattern` is quoted as the EXPRESSION the value
/// must match rather than as the model's anchored literal — the anchors make it a whole-value
/// match, which "must satisfy regular expression pattern" already says; and an enumerated
/// type's admissible set is listed as the set this service states for that type
/// ([`admissible_set`]) — the values it offers, in the order it states them — rather than as
/// the model's whole declared list.
fn clause(violation: &Violation) -> String {
    let stated = violation.message();
    let requirement = match stated.split_once(CONSTRAINT_PREAMBLE) {
        Some((_, requirement)) => requirement,
        // A clause in some other shape carries no requirement to restate; the framework's
        // own wording stands.
        None => return stated,
    };
    let requirement = match &violation.kind {
        ViolationKind::Pattern(pattern) => {
            let opened = pattern.strip_prefix('^').unwrap_or(pattern);
            let unanchored = opened.strip_suffix('$').unwrap_or(opened);
            requirement.replace(pattern.as_str(), unanchored)
        }
        // The set the framework listed from the model's declaration, restated as the set
        // this service states for that enumerated type. Both renderings are built from the
        // same declared values, so the two cannot drift.
        ViolationKind::EnumValue(allowed) => {
            requirement.replace(&allowed.join(", "), &admissible_set(allowed).join(", "))
        }
        _ => requirement.to_string(),
    };
    // No clause of this front door names a value: not one that was sent, and not one that was
    // NOT sent either — an absent member leaves the value token out of the clause entirely
    // rather than standing the word `null` in for the value it never carried.
    format!(
        "Value at '{}'{CONSTRAINT_PREAMBLE}{requirement}",
        violation.path
    )
}
