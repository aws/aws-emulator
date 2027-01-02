// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice` service: how it claims requests and how it words the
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
//! Three of those seams are taken here. `override_refusal` words a framework refusal the
//! way this service words one (below), and `override_operation` plus `definition` are
//! taken for the reasons named in [`query_error_envelope`]: an awsQuery error response
//! carries a `<RequestId>` element in its `<ErrorResponse>` envelope, which the
//! framework's renderers omit, and an environment's events are PUBLISHED to the Amazon SNS
//! topic its configuration names, which no single operation owns.
//! `override_operation` wraps the operation the routing table
//! names, so the element reaches a handler-returned error, the scaffold's 501 and a
//! refusal raised while serving it, and the [`ElasticBeanstalkDefinition`] this file hands
//! back from `definition` adds it to a routing failure, a transport failure and a
//! pre-dispatch refusal. Everything else about those paths — status, `<Type>`, `<Code>`,
//! `<Message>` — stays with the framework.
//!
//! The table that wrapper and the router both resolve an operation from is this service's
//! AUDIT leg ([`management_events`]), where each modelled operation is served behind the
//! recorder and behind [`constraint_clauses`], the layer that states the two things about a
//! constraint-refusal clause the framework's walk alone cannot: the value the request
//! carried quoted in full,
//! and the one requirement this service applies that the model declares no `@pattern` for.
//! Both need the REQUEST, which the refusal seam below is not handed. What a clause states
//! at a COLLECTION member needs neither — the requirement set its ELEMENT shape carries is a
//! property of the model — so that reading lives in [`element_constraint_sets`], beside the
//! clause the refusal seam builds around it. And the envelope wrapper is where the
//! finished document is held to the one resolution this service reports an instant at
//! ([`reported_instants`]), which belongs to the response rather than to any one operation.

pub mod authorization;
pub mod constraint_clauses;
pub mod element_constraint_sets;
pub mod environment_plane;
/// This front door's AUDIT leg: every call it serves is recorded as a management event of
/// the account and published onto the default event bus while a trail of the Region is
/// logging calls of its kind. It is also the table this service ROUTES from, so no request
/// that names a modelled operation can be served by a path that records nothing.
pub mod management_events;
pub mod query_error_envelope;
pub mod reported_instants;
pub mod unapplied_environment_info_type;

use query_error_envelope::{ElasticBeanstalkDefinition, RequestIdEnvelopeOperation};
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: ElasticBeanstalkDefinition<Eng>,
    /// The envelope wrapper every routable request is served through. Held in a field,
    /// built once, because `override_operation` hands back a reference to it.
    envelope: RequestIdEnvelopeOperation<Eng>,
    /// The ENVIRONMENT data plane: the traffic a client sends to the address an
    /// environment publishes, which names no modelled operation. Held in a field
    /// for the same reason.
    environment_plane: environment_plane::EnvironmentPlane<Eng>,
    /// The one shared engine, which the data plane's CLAIM reads the store
    /// through: `can_handle` is answered from the records this service holds.
    engine: Arc<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: ElasticBeanstalkDefinition::new(Arc::clone(&engine)),
            envelope: RequestIdEnvelopeOperation::new(Arc::clone(&engine)),
            environment_plane: environment_plane::EnvironmentPlane::new(Arc::clone(&engine)),
            engine,
        }
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn ErasedServiceDefinition {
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
            Some(key) if key == self.entry.identity().signing_name() => true,
            // And an ENVIRONMENT's own traffic: a request addressed to the
            // address an environment of this store publishes
            // ([`environment_plane::claims_parts`]). Such a request names no
            // modelled operation and carries no credential scope naming this
            // service — a client of a published address has no AWS credential to
            // sign with — so the front door answered a routing failure for the
            // one address this service told the caller to use.
            //
            // Asked whatever route key the request resolved, because the
            // published address is a NAME whose first label is the environment's
            // CNAME prefix: that label names no service, so the key resolved from
            // it is the prefix itself. The claim is narrowed to an environment
            // this service HOLDS, so a request addressed to another service's
            // host is not claimed here.
            //
            // WHAT THE CLAIM REACHES, and what it does not. The address is the
            // only selector, exactly as it is for the environment AWS publishes:
            // an Elastic Beanstalk environment's endpoint is a web server its
            // operator put on the public internet, which answers any client with
            // no AWS credential of any kind — so there is no credential on this
            // path to examine, and demanding one would make the one address this
            // service tells a caller to use unreachable. What such a request
            // reaches is the DEPLOYED APPLICATION and nothing else
            // ([`environment_plane::serve`], which runs the deployment the store
            // holds for the addressed environment and answers what the
            // application answered): no stored control-plane record, no
            // credential, no other environment's address, and no modelled
            // operation of this service — every one of those stays behind the
            // routing key above and the signature the front door verifies for it.
            _ => environment_plane::claims_parts(&*self.engine, parts),
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // An ENVIRONMENT's own traffic is served by the data plane, which is the
        // one request this service answers that names no modelled operation by
        // construction (no modelled operation is bound at an environment's
        // address). It gets first refusal, so the claim `can_handle` made and the
        // serving are decided by the one rule.
        if self.environment_plane.claims(req) {
            return Some(&self.environment_plane as _);
        }
        // Every request the generated routing table can serve is served through the
        // envelope wrapper, which delegates to that same table entry and then adds the
        // `<RequestId>` the awsQuery error envelope carries (see
        // [`query_error_envelope`]). The routing stays the model's: a request whose
        // `Action` names no modelled operation is declined here, so the framework answers
        // it as the unroutable request it is — through the definition above, which adds
        // the element to that answer too.
        self.entry.routes(req).then_some(&self.envelope as _)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a rule the model declares). Two
        // DIFFERENT failures arrive here and Elastic Beanstalk names them with two
        // different codes:
        //
        // * an absent required parameter -> `MissingRequiredParameter`
        //   (`TerminateEnvironment$EnvironmentId`: "If you do not specify
        //   either, Elastic Beanstalk returns MissingRequiredParameter error.")
        // * a value outside a modelled constraint (an enumerated value set, a
        //   `@length` or `@range` bound, a `@pattern`) -> `ValidationError`, the
        //   awsQuery request-validation code. This refusal is raised BEFORE any
        //   handler runs, so it is a statement about the SHAPE of the request and
        //   not about the account's state — which is why it must not borrow
        //   `InvalidParameterValue`, the code this service documents for a
        //   well-formed parameter that cannot be used (`CreateEnvironment`
        //   `$EnvironmentName`: "If the specified name already exists in the
        //   region, Elastic Beanstalk returns an InvalidParameterValue error").
        //   Handlers raise that one themselves, once identity is resolved.
        //
        // Both the code and the message are replaced together, so a client that
        // branches on the code reads one that matches the prose. An
        // authentication refusal keeps the framework's wording.
        match refusal {
            Refusal::Invalid(violations) if !violations.is_empty() => {
                let all_absent = violations.iter().all(|violation| {
                    violation.kind == smithy_server_runtime::ViolationKind::MissingRequiredMember
                });
                if all_absent {
                    return Some(Refused {
                        code: crate::scaffolded::MISSING_REQUIRED_PARAMETER.to_string(),
                        message: violations
                            .iter()
                            .map(smithy_server_runtime::Violation::message)
                            .collect::<Vec<String>>()
                            .join(" "),
                    });
                }
                // Reaching here means at least one value was read and failed a
                // constraint. A refusal that mixes the two classes does not arrive
                // from the wire: absence is found while READING the request, which
                // stops before the constraint walk over what was read, so an
                // absent required member is always refused on its own.
                Some(Refused {
                    code: crate::scaffolded::VALIDATION_ERROR.to_string(),
                    message: validation_error_message(violations),
                })
            }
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

/// The marker the framework's own clause is built
/// around: [`smithy_server_runtime::Violation::message`] renders
/// `Value '<v>' at '<path>' failed to satisfy constraint: <requirement>`, and the
/// requirement itself is what AWS nests when the offending value is a COLLECTION
/// ELEMENT. `Violation::requirement` is private to the framework, so the
/// requirement is recovered from the one rendering that states it rather than
/// spelled a second way here (which would let the two drift apart).
const CONSTRAINT_MARKER: &str = "failed to satisfy constraint: ";

/// AWS's standard request-validation message, built from the request:
///
/// ```text
/// <N> validation error(s) detected: Value '<value>' at '<member path>' failed to
/// satisfy constraint: <requirement>[; …]
/// ```
///
/// `N` counts the MEMBERS that failed, not the values: several bad elements of
/// one list are one violation of that list member, reported with the offending
/// elements bracketed and the element shape's requirement set nested, which is the
/// form AWS answers a list-of-enum member with
/// (`Value '[<bad>]' at 'attributeNames' failed to satisfy constraint: Member must
/// satisfy constraint: [Member must satisfy enum value set: [...]]`).
///
/// Every violation yields exactly one clause, so for the non-empty violation list
/// this is only ever called with (see `override_refusal`'s guard) the count is at
/// least one and the envelope's noun is never read off an empty list.
fn validation_error_message(violations: &[smithy_server_runtime::Violation]) -> String {
    // Every clause is built from the violation as THIS service states it, so the
    // value set an enum violation lists is the published one wherever a clause
    // carries it — a collapsed collection clause and a plain member clause alike.
    let stated: Vec<smithy_server_runtime::Violation> = in_stated_clause_order(violations)
        .into_iter()
        .map(as_this_service_states_it)
        .collect();
    let clauses = violation_clauses(&stated);
    let noun = if clauses.len() == 1 {
        "validation error"
    } else {
        "validation errors"
    };
    format!(
        "{} {noun} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// The order this service states a refusal's clauses in: by the MEMBER OF THE INPUT each was
/// found at, as the front door enumerates them.
///
/// Not the walk's own order, which is the input shape's member order: a refusal of a
/// request whose `EnvironmentName` and `ApplicationName` both break their `@length`
/// maximum is recorded stating the environment's clause FIRST, where that shape declares
/// the application's member before it. The order is the one
/// [`::service_common::validation_message::in_hashed_member_order`] states — a front door that
/// holds what it found per MEMBER in a hash table keyed on that member, read by ascending
/// bucket — which is the SAME table this service's refusals list an enumerated type's value set
/// from ([`as_this_service_states_it`]), so the two readings of one front door cannot disagree.
///
/// The key is the member of the INPUT, not the path the finding was reported at, so every
/// finding about ONE member travels with it however deep the offending value sat: a request
/// whose `OptionSettings` carries several elements with an over-long `ResourceName` is refused
/// stating one clause per offending element, at that element's own path, in the order the
/// request carried them — the order the walk reached them in — rather than scattered among the
/// buckets those paths would each hash to.
///
/// STABLE over the member, so two requirements of ONE member keep the order they were put in
/// — the member's own expression before its bounds ([`constraint_clauses`]) — and only the
/// members move.
fn in_stated_clause_order(
    violations: &[smithy_server_runtime::Violation],
) -> Vec<&smithy_server_runtime::Violation> {
    ::service_common::validation_message::in_hashed_member_order(violations)
}

/// `violation` as this service states it: the tree's one restatement of an
/// enumerated value set in the order THIS SERVICE lists that set in
/// ([`::service_common::validation_message::in_hashed_enum_order`]).
///
/// This front door holds the values a member admits in a HASH TABLE keyed on each
/// value's own text and enumerates the table rather than the enum's declaration,
/// so a refusal lists them by ascending bucket — which is neither the model's
/// order nor a sorted one. The order is COMPUTED from the declared values
/// themselves, so it belongs to the enumerated TYPE: every member targeting one
/// enum is stated alike, in any operation and at any depth, and an enum the model
/// gains needs no row anywhere.
///
/// Only the REQUIREMENT half moves: the member path, the value echoed back and the
/// requirement's wording all keep coming from the framework, so a clause this
/// passes through cannot say anything different from one it does not — and which
/// values a member ADMITS is untouched, because that stays the enum the member
/// targets.
fn as_this_service_states_it(
    violation: &smithy_server_runtime::Violation,
) -> smithy_server_runtime::Violation {
    ::service_common::validation_message::in_hashed_enum_order(violation)
}

/// One clause per failing MEMBER, in the order the walk found them.
///
/// A violation whose path ends at a collection ELEMENT (`<member>.<index>.member`)
/// is attributed to the collection member itself, so two bad elements of one list
/// collapse into a single clause listing both values — and so do two constraints
/// ONE element broke, because the requirement such a clause nests is the element
/// shape's whole set ([`element_constraint_sets::stated_element_set`]) rather than
/// the one constraint that failed: a member whose elements are at fault is one
/// validation error, whatever its elements broke.
fn violation_clauses(violations: &[smithy_server_runtime::Violation]) -> Vec<String> {
    /// One collection member's violations: where its clause belongs in the
    /// output, which member and requirement identify the group, the ELEMENTS that
    /// failed and the paths they were reported at. The slot lives on the group, so
    /// the clause can only ever be written where the group was opened.
    struct Collapsed {
        slot: usize,
        member: String,
        requirement: String,
        values: Vec<String>,
        /// The element paths already quoted, so one element breaking two of its
        /// shape's constraints is quoted ONCE: the clause lists the offending
        /// elements, not the constraints they broke.
        positions: Vec<String>,
    }

    let mut collapsed: Vec<Collapsed> = Vec::new();
    let mut clauses: Vec<String> = Vec::new();
    for violation in violations {
        let Some(member) = collection_member_path(&violation.path) else {
            clauses.push(violation.message());
            continue;
        };
        let requirement = nested_requirement(member, violation);
        let value = violation.value.clone().unwrap_or_else(|| "null".to_string());
        if let Some(group) = collapsed
            .iter_mut()
            .find(|group| group.member == member && group.requirement == requirement)
        {
            if !group.positions.contains(&violation.path) {
                group.positions.push(violation.path.clone());
                group.values.push(value);
            }
            continue;
        }
        collapsed.push(Collapsed {
            // The clause is rendered once the group is complete; its place in the
            // output is taken now, so the order the violations arrived in holds.
            slot: clauses.len(),
            member: member.to_string(),
            requirement,
            values: vec![value],
            positions: vec![violation.path.clone()],
        });
        clauses.push(String::new());
    }
    for group in collapsed {
        clauses[group.slot] = format!(
            "Value '[{}]' at '{}' failed to satisfy constraint: {}",
            group.values.join(", "),
            group.member,
            group.requirement
        );
    }
    clauses
}

/// The requirement a clause stated at the collection member `member` nests: every
/// requirement that member's ELEMENT shape carries, read off the model
/// ([`element_constraint_sets::stated_element_set`]).
///
/// A member the model declares no element constraint set for falls back to the one
/// requirement this element broke, bracketed the same way: a clause with less in it
/// than AWS states, never one stating a requirement no shape of this model carries.
fn nested_requirement(member: &str, violation: &smithy_server_runtime::Violation) -> String {
    element_constraint_sets::stated_element_set(member).unwrap_or_else(|| {
        ::service_common::validation_message::element_set_requirement(&[requirement_of(violation)])
    })
}

/// The requirement the framework states for `violation` — the text after the LAST
/// [`CONSTRAINT_MARKER`] in a clause rendered with NO value attached.
///
/// Both halves of that matter: a clause rendered WITH the value starts with the
/// caller's own bytes (`Value '<value>' at '<path>' …`), and a member path can
/// carry a caller-chosen map key, so splitting at the FIRST marker would let
/// request text become the "requirement" this nests into a collapsed clause.
/// Dropping the value and splitting at the LAST marker leaves nothing a caller
/// controls on the requirement side.
///
/// This is the requirement half of a validation message, which
/// `services/common/src/validation.rs` lists under "Still to migrate here" —
/// every service words it identically. Delete this function in favour of that
/// module's own once it carries it; only the envelope around the clauses
/// (`N validation error(s) detected`, the collapse of collection elements) is
/// this service's dialect.
fn requirement_of(violation: &smithy_server_runtime::Violation) -> String {
    let stated = smithy_server_runtime::Violation {
        path: violation.path.clone(),
        kind: violation.kind.clone(),
        value: None,
        sensitive: violation.sensitive,
    }
    .message();
    match stated.rsplit_once(CONSTRAINT_MARKER) {
        Some((_, requirement)) => requirement.to_string(),
        // Not a clause this framework built: keep what it said rather than
        // inventing a requirement for it.
        None => violation.message(),
    }
}

/// The collection member a dotted path ends in an ELEMENT of, if it does:
/// `attributeNames.1.member` -> `attributeNames`. A path that ends anywhere else
/// — a plain member, or a struct member inside a list element
/// (`optionSettings.1.member.namespace`, which AWS reports at that full path) —
/// yields `None`.
fn collection_member_path(path: &str) -> Option<&str> {
    let (head, index) = path.strip_suffix(".member")?.rsplit_once('.')?;
    let indexed = !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit());
    indexed.then_some(head)
}
