// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions` service: how it claims requests and how it words the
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
//!   renders the protocol-correct default, which for the awsJson protocol this
//!   model declares is **501 `NotImplemented`** in the media type that protocol
//!   declares (`application/x-amz-json-1.0`). This is the one place in this crate
//!   that states that status — the seam below points here rather than restating
//!   it, and `tests/all/unrouted_operation.rs` pins it on the wire; the
//!   per-protocol table it comes from lives in
//!   [`smithy_server_runtime::pre_dispatch`], which is where to look for a
//!   protocol other than this one. Return `Some(resp)` to answer in your own
//!   envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//! - `override_protocol` — the codec this service's own responses are serialized
//!   in. Set here, because the endpoint that serves this service announces a
//!   version of the awsJson family other than the one the model declares (see
//!   "The media type this service announces" below).
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ## The media type this service announces
//!
//! ONE media type, on every answer THIS SERVICE builds: `application/x-amz-json-1.1`.
//! The model declares `awsJson1_0`, but the endpoint that serves this service answers
//! the 1.1 media type on a request it SERVED and on the modelled failures it decides
//! itself, and a client (or proxy) that keys its JSON-RPC parsing off the response
//! content-type reads the version the response announces, not the model's. Both
//! versions of the awsJson family carry ONE codec — the body bytes are identical — so
//! the announced version is all [`Service::override_protocol`] changes here.
//!
//! A success, a failure this service's handler raises, the refusal of an input the
//! seam below states and the refusal of a principal it states ahead of that therefore
//! all announce the same one media type: each reads the answering codec off
//! [`answering_protocol`] rather than holding one of its own, so no two answers of
//! this service can announce different protocols. What a request is READ with stays
//! the model's codec, which is what the request was sent in.
//!
//! The envelopes the framework renders in FRONT of this service — naming no modelled
//! operation, a transport-level failure — are not answers this service produced and
//! keep the version the model declares.
//!
//! ## What is decided before the request's own input is read
//!
//! IAM decides a signed call ahead of the service, so the decision is taken in FRONT
//! of the input: [`Authorized`] asks [`crate::state::authorization::authorize`] and
//! answers the modelled `AccessDeniedException` (403) for a caller no readable
//! statement allows, and only an allowed request reaches the input validation
//! [`ModelledValidation`] owns. Were the order the other way round, a denied caller
//! sending a refusable body would be told which of its own members this service
//! refuses and why — a read of its request the 403 withholds — while the identical
//! caller sending an acceptable body would be refused 403, leaving whether the
//! modelled refusal is reached at all to the body's validity.

use smithy_server_runtime::{
    http, BoxFuture, DeserializableStruct, ErasedOperation, Operation, OperationError, Refusal,
    Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The codec every answer this service builds is serialized in, built once here
    /// because [`Service::override_protocol`] hands back a borrow of `self`. See "The
    /// media type this service announces" in the module docs for why it is not the
    /// model's.
    protocol:
        aws_smithy_schema_server::HttpRpcServerProtocol<aws_smithy_schema_server::json::JsonCodec>,
    /// Serves `ListRecommendedActions` behind IAM's decision, which is taken before
    /// the request's own input is read; see [`Authorized`].
    authorized: Authorized<Eng>,
}

/// The codec an answer THIS SERVICE builds is serialized in: the one
/// [`Service::override_protocol`] selects when it selects one, else the model-derived
/// codec — the same selection the framework's own dispatch makes for a handler's
/// success and for the modelled failures it raises, so the seams in this file cannot
/// announce a media type the generated walk does not.
fn answering_protocol(svc: &dyn Service) -> &dyn smithy_server_runtime::ServerHttpProtocol {
    svc.override_protocol()
        .unwrap_or_else(|| svc.definition().protocol())
}

/// Serves `ListRecommendedActions`, stating a refused input in the operation's own
/// modelled `ValidationException` instead of the framework's generic refusal.
///
/// WHY this is a seam and not a line in the handler: `ValidationException` models
/// `reason` (REQUIRED) and `fieldList` beside `message`, and the framework
/// validates every modelled constraint — `ActionFilter$key` and `$matchOption` are
/// enum shapes, `FilterValues` has a minimum length, `MaxResults` a range — BEFORE
/// a handler runs, rendering a violation as the protocol's generic refusal body,
/// which carries `message` alone. A client deserializing that error gets null for a
/// member the model marks required, so `reason`-based branching and per-field
/// reporting are impossible. The refusal is therefore stated HERE, where the
/// violations the boundary found are still in hand, through the same
/// [`crate::ops::list_recommended_actions::field_validation_failed`] rendering the
/// handler's own refusals use; a request with no violation is handed to the
/// generated walk unchanged.
///
/// That covers EVERY way this input can be refused, not only the member-level
/// ways: a request the codec cannot read at all — a member present with a value of
/// the wrong JSON type, a body that is not the input object — is refused here too,
/// as the modelled `cannotParse`
/// ([`crate::ops::list_recommended_actions::cannot_parse_input`]). Handing that
/// class to the generated walk would render exactly the generic body described
/// above, so the one class of input this service calls unreadable would be the one
/// whose refusal states no `reason`.
///
/// Generic over the engine type for the same reason the rest of this file is: the
/// operation whose schema and routing key it reads is, so naming a concrete engine
/// here would let this seam drift from the service the router mounts.
struct ModelledValidation<Eng>(::std::marker::PhantomData<Eng>);

/// IAM's decision, taken in FRONT of the input validation [`ModelledValidation`]
/// owns: a request no readable statement allows — or one an explicit `Deny` covers —
/// is answered the modelled `AccessDeniedException` (403) and never reaches the
/// validation seam, the boundary walk or the handler.
///
/// WHY it is a layer and not a line inside that seam: the decision is a property of
/// the request's IDENTITY and the action it names rather than of what its body
/// carries, so it belongs ahead of everything that reads the body — which is what
/// makes the answer to a refused principal the same whatever it sent, and what the
/// handler states as its own order
/// ([`crate::ops::list_recommended_actions`]). The handler keeps that gate: it is the
/// operation's own contract wherever the operation is reached from, and the decision
/// is a read of the stored documents, so taking it again cannot change the answer.
///
/// It holds the shared engine because that is what the caller's identity and the
/// policy documents in force on it are read through
/// ([`crate::state::authorization`]), and the operation's identity comes from the
/// operation itself ([`ModelledValidation::operation_name`]) rather than being
/// spelled here.
struct Authorized<Eng> {
    /// The validation front an allowed request is handed to, unchanged.
    validated: ModelledValidation<Eng>,
    /// The shared engine the decision reads the caller and its policies through.
    engine: Arc<Eng>,
}

/// Why this operation refuses the request's input, in the two classes the modelled
/// `ValidationExceptionReason` distinguishes.
///
/// Both are stated in the operation's own `ValidationException`, which is what this
/// seam exists for: neither class may reach the framework's generic refusal body,
/// where the REQUIRED `reason` cannot travel.
enum InputRefusal {
    /// Values the service READ and does not accept — an absent required member, a
    /// value outside a modelled constraint, a value outside an enum's set. Stated
    /// as `fieldValidationFailed`, one `fieldList` entry per violation.
    Refused(Vec<smithy_server_runtime::Violation>),
    /// A value the service could not READ at all. Stated as `cannotParse`, with one
    /// `fieldList` entry per input member whose value could not be read — empty when
    /// the body names none, as a body that is not even an object does not. Each
    /// member is carried as the FACTS the refusal states about it
    /// ([`crate::ops::list_recommended_actions::UnreadableMember`]) rather than as
    /// the codec's own explanation, which for some reading failures spells out the
    /// value the request sent.
    Unreadable(Vec<crate::ops::list_recommended_actions::UnreadableMember>),
}

impl<Eng: Send + Sync + 'static> ModelledValidation<Eng> {
    /// How `req`'s input is refused, read the way the framework's own walk reads it:
    /// deserialize the input against the operation's schema, then validate the built
    /// value against it. `None` means this operation has nothing to restate — either
    /// the input is valid, or the boundary refused the request for a reason that is
    /// not this input's content (an authentication refusal, a body the transport
    /// could not read), whose status and envelope the framework owns.
    fn refusal(
        protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<InputRefusal> {
        let schema = Self::input_schema();
        let error = match protocol.deserialize_input(req, schema) {
            Ok(mut deser) => {
                match <crate::ops::types::ListRecommendedActionsInput as DeserializableStruct>::deserialize(
                    &mut *deser,
                ) {
                    // A built input: every modelled constraint, in one walk.
                    Ok(input) => {
                        let violations = aws_smithy_schema_server::constraints::validate(
                            &input, schema,
                        );
                        return (!violations.is_empty())
                            .then_some(InputRefusal::Refused(violations));
                    }
                    // Absence is found while READING the request, so it arrives as a
                    // codec error; `refusal_of` gives it the same structured form a
                    // constraint violation has.
                    Err(e) => aws_smithy_schema_server::ProtocolError::Serde(e),
                }
            }
            Err(e) => e,
        };
        match smithy_server_runtime::refusal_of(&error) {
            Some(Refusal::Invalid(violations)) if !violations.is_empty() => {
                Some(InputRefusal::Refused(violations))
            }
            // A codec failure with no member-level form, which is the rest of
            // `ProtocolError::Serde`: a member whose value is of the wrong JSON
            // type, a body that is not the input object, JSON that does not parse.
            // The service could not READ the request, so it is refused as
            // `cannotParse` rather than handed on to the generated walk, which would
            // re-read the same body, fail the same way and render the generic body.
            _ => match error {
                aws_smithy_schema_server::ProtocolError::Serde(_) => Some(
                    InputRefusal::Unreadable(Self::unreadable_members(protocol, req)),
                ),
                _ => None,
            },
        }
    }

    /// Each input member whose own value the codec could not read, named the way the
    /// boundary validator names a member, with the FACTS this service's refusal
    /// states about it: the class of JSON value the member carried and, where that
    /// class is one the member's modelled type cannot be read from at all, that type.
    ///
    /// Found by reading each member of the body ON ITS OWN through the SAME codec
    /// that failed on the whole body: a member that reads in isolation is not one the
    /// codec choked on, and one that does not read is reported. Only keys the MODEL
    /// declares as members of this input are read back, so the work is bounded by the
    /// input shape rather than by how many keys a request carries, a key the codec
    /// skips as unknown is never reported, and every name a refusal states is one the
    /// model declares.
    ///
    /// What is NOT carried out of here is the codec's own explanation of the reading
    /// failure: for some failures it interpolates the value the request sent (a
    /// number no integral type holds), and no refusal of this input states a value
    /// the request carried. The class and the modelled type are the two facts a
    /// caller has to reconcile, and both are read off the value's JSON type and the
    /// model — through the shared reader every request layer in this tree shares
    /// (`service_common::json_wire_values`), so this service cannot disagree with
    /// them about what reads into what.
    ///
    /// An empty answer is the honest one for a body with no member to name — one that
    /// is not an object, or does not parse as JSON at all — and the model allows it:
    /// `fieldList` is optional where `reason` is not.
    ///
    /// The body is read here the way the read that FAILED read it: through the shared
    /// reading of a request's body with the content codings it TRAVELLED under undone
    /// ([`service_common::transport_decoded_body`]), which is the body
    /// `deserialize_input` above hands the codec. `content-encoding` says how the body
    /// travelled rather than what it says, so a reader here that took the bytes as they
    /// arrived would read a compressed body as if the compressed bytes were the document,
    /// name no member of it, and leave the DETAIL of this refusal following from the
    /// transport coding instead of from the request.
    fn unreadable_members(
        protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Vec<crate::ops::list_recommended_actions::UnreadableMember> {
        let schema = Self::input_schema();
        let Some(body) = service_common::transport_decoded_body::decoded(req) else {
            return Vec::new();
        };
        let Ok(serde_json::Value::Object(members)) =
            serde_json::from_slice::<serde_json::Value>(&body)
        else {
            return Vec::new();
        };
        members
            .iter()
            .filter_map(|(key, value)| {
                let declared = service_common::json_wire_values::member_by_wire_name(schema, key)?;
                let mut only = serde_json::Map::new();
                only.insert(key.clone(), value.clone());
                let probe = aws_smithy_runtime_api::http::Request::new(
                    aws_smithy_types::body::SdkBody::from(
                        serde_json::Value::Object(only).to_string(),
                    ),
                );
                let mut deser = protocol.deserialize_input(&probe, schema).ok()?;
                let error = <crate::ops::types::ListRecommendedActionsInput as DeserializableStruct>::deserialize(
                    &mut *deser,
                )
                .err()?;
                // A member ABSENT from a one-member body is not a member that could
                // not be read: that is what the whole-body read reports, and it
                // already has a member-level form of its own.
                if matches!(
                    error,
                    aws_smithy_schema::serde::SerdeError::MissingMember { .. }
                ) {
                    return None;
                }
                Some(crate::ops::list_recommended_actions::UnreadableMember {
                    path: aws_smithy_schema_server::constraints::path::member(key),
                    class: service_common::json_wire_values::json_value_class(value),
                    // The member's modelled type is named only where the value's
                    // class cannot be read into it AT ALL. A value that does read at
                    // this level and failed deeper inside is not a mismatch of this
                    // member's type, and is not stated as one.
                    unreadable_as: (!service_common::json_wire_values::reads_as(
                        declared.shape_type(),
                        value,
                    ))
                    .then_some(declared.shape_type()),
                })
            })
            .collect()
    }

    /// The operation's input schema — read off the operation itself, never spelled
    /// out here, so this seam validates exactly what the generated walk validates.
    fn input_schema() -> &'static aws_smithy_schema::Schema {
        <crate::ops::list_recommended_actions::ListRecommendedActions<Eng> as Operation>::INPUT_SCHEMA
    }

    /// The routing key the model names this operation by.
    fn operation_name() -> &'static str {
        <crate::ops::list_recommended_actions::ListRecommendedActions<Eng> as Operation>::NAME
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for ModelledValidation<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            // A request is READ in the codec it was sent in, which is the model's, and
            // the refusal is ANSWERED in the codec every answer this service builds
            // announces (see the module docs): both awsJson versions carry one codec,
            // so the two differ in the announced version alone.
            let protocol = svc.definition().protocol();
            if let Some(refusal) = Self::refusal(protocol, req) {
                let modeled = match refusal {
                    InputRefusal::Refused(violations) => {
                        crate::ops::list_recommended_actions::field_validation_failed(&violations)
                    }
                    InputRefusal::Unreadable(members) => {
                        crate::ops::list_recommended_actions::cannot_parse_input(&members)
                    }
                };
                return answered(svc, req, answering_protocol(svc), &modeled);
            }
            // Nothing to restate: run the generated deserialize -> validate ->
            // handle -> serialize walk. Reached through the routing table rather than
            // through `override_operation`, which would route straight back here.
            // The walk reads and validates the body again — the price of answering a
            // refusal in the modelled shape, paid once per request on a body the
            // transport has already bounded.
            match svc.definition().routing_table().get(Self::operation_name()) {
                Some(op) => op.run(svc, req, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Authorized<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            // IAM's decision, taken before anything of the request's own input is
            // read: a caller no readable statement allows — or one an explicit `Deny`
            // covers — is answered the modelled `AccessDeniedException` here, so it is
            // told nothing about its own request and nothing of the inventory,
            // whatever its body carried.
            if let Err(denied) = crate::state::authorization::authorize(
                &*self.engine,
                ctx,
                ModelledValidation::<Eng>::operation_name(),
            ) {
                let modeled =
                    crate::ops::list_recommended_actions::ListRecommendedActionsErrorModeled::AccessDeniedException(
                        denied,
                    );
                // The media type every answer of this service announces: what a client
                // keys its parsing off is the version the RESPONSE announces, and an
                // authorization failure announces the one a success and a refusal of an
                // input announce (see the module docs).
                return answered(svc, req, answering_protocol(svc), &modeled);
            }
            self.validated.run(svc, req, ctx).await
        })
    }

    /// The schemes [`ModelledValidation`] answers with, which is the framework's
    /// default for an author-written operation: `None`, which defers to the modelled
    /// operation the request's routing key names — this one — so standing in front of
    /// it changes nothing about how a request to it is signed, which the model
    /// decides.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.validated.auth_schemes()
    }
}

/// The wire answer stating `modeled`, serialized through `protocol` — the one
/// rendering both seams above answer a modelled failure with, so a refusal of an
/// input and a refusal of the principal are built the same way and differ only in the
/// error they state. `protocol` is the model-derived codec in both, read off the
/// entry rather than held anywhere in this file.
///
/// A serializer failure is handed to the entry's framework rendering, the same
/// fallback the generated walk's own serialize step falls back to.
fn answered(
    svc: &dyn Service,
    req: &aws_smithy_runtime_api::http::Request,
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    modeled: &crate::ops::list_recommended_actions::ListRecommendedActionsErrorModeled,
) -> aws_smithy_runtime_api::http::Response {
    protocol
        .serialize_error(
            modeled.as_serializable(),
            modeled.variant_schema(),
            modeled.shape_name(),
            modeled.http_status(),
        )
        .unwrap_or_else(|e| svc.definition().framework_error_response(e, req))
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    ///
    /// This is also where this service's store is installed
    /// ([`crate::state::install_service_state`]): the emulator runs this constructor
    /// once per service as it boots, so the inventory the store starts with — and
    /// the instant stamped on each of its records — is fixed at the emulator's start
    /// rather than by whichever request reaches the store first.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        crate::state::install_service_state(&*engine);
        Self {
            // The version this endpoint announces, which is not the model's; see "The
            // media type this service announces" in the module docs.
            protocol: aws_smithy_schema_server::AwsJson11(),
            // The decision in front of the operation reads the caller's policies
            // through the SAME engine the operations are built from.
            authorized: Authorized {
                validated: ModelledValidation(::std::marker::PhantomData),
                engine: Arc::clone(&engine),
            },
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
        // One case needs it: `ListRecommendedActions`, so that IAM's decision is
        // taken before the request's own input is read ([`Authorized`]) and a refused
        // input is stated in that operation's own modelled `ValidationException` —
        // with the modelled `reason` and `fieldList` — instead of the framework's
        // generic refusal body. See [`ModelledValidation`] for why that cannot be done
        // from inside `handle`. The operation name is read from the model, not spelled
        // out, and a request naming any other operation is left to the generated
        // routing table.
        let routing_key = self.definition().protocol().routing_key(req).ok()?;
        (routing_key == ModelledValidation::<Eng>::operation_name())
            .then_some(&self.authorized as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // Nothing to reword here: a refusal of this service's one operation never
        // reaches this seam. `ModelledValidation` answers it BEFORE the framework
        // renders it, because the words are not the problem — the generic refusal
        // body cannot carry the modelled `reason`/`fieldList` members at all, and
        // `Refused` is only a code and a message.
        let _ = refusal;
        None
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation. Left to the entry's protocol-correct default, whose
        // status and media type the module docs above state once: naming no operation
        // is refused in FRONT of the service, like an unmodelled member value, so it
        // is not a response the service produced.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // A transport-level failure the router detects before naming an operation (a
        // malformed `aws-chunked` body). Left to the entry's protocol-correct
        // rendering: the error arrives BORROWED and is not `Clone`, so it cannot be
        // re-rendered here, and the default renderer consumes the owned one.
        let _ = error;
        None
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The endpoint that serves this service announces `application/x-amz-json-1.1`
        // on every answer it builds, while the model declares `awsJson1_0`; the two
        // versions share one codec, so this changes the announced version alone. See
        // "The media type this service announces" in the module docs.
        Some(&self.protocol)
    }
}
