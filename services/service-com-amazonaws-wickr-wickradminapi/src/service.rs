// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-wickr-wickradminapi` service: how it claims requests and how it words the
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
//! - `override_operation` — EDITED HERE. The routing key, the handler and the store
//!   stay the generated table's; `GetNetwork` alone is served through
//!   [`network_ownership::OwnershipFirst`], because this API resolves ownership of a
//!   `networkId` path label before it validates the label's shape (see "Why this file
//!   denies a network id" below); the operations whose path label is a resource ID are
//!   served through a [`resolved_id_label::ResolvedIdLabel`], because this API turns such a
//!   label down itself rather than at the model's constraint boundary (see "Why this file
//!   refuses an id label" below); every operation that carries a request BODY is served
//!   behind that operation's [`request_body_door::RequestBodyDoor`], because this API
//!   validates a body against the model at a layer ahead of its own errors (see "Why this
//!   file turns a body down" below); and the answers of the two operations that name one
//!   bot, of `GetSecurityGroup` and of the three operations of the
//!   `/tags/{arn}` surface are finished so that the refusal each states for the resource it
//!   cannot report names no error shape of this model on this API's wire — the security-group
//!   one as the bare sentence it serves (see "Why some refusals name no error shape of this
//!   model" below).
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
//! FOUR seams are taken here. Three of them are for one reason: every response of this
//! service carries the envelope stated in [`response_envelope`] — the charset-qualified
//! media type and an entity tag over the body — which is a property of the channel rather
//! than of any one operation, so it is applied at every seam that can answer: the
//! centralized walk (`override_operation`), an unroutable request
//! (`override_routing_error`) and a transport-level failure (`override_framework_error`).
//! Routing, status, codes, messages and every body byte stay with the framework.
//!
//! ## Why this file denies a network id
//!
//! The fourth is `override_operation`'s other half. Reading one network is an ownership
//! question before it is anything else: this API resolves ownership of the `networkId`
//! path label before it validates the label's shape, so a label it cannot own is denied
//! rather than reported back as a malformed value. The framework's request walk runs the
//! other way round — the model's constraint traits are checked before any handler runs —
//! so without a seam a label outside `NetworkId` is answered with the boundary's refusal
//! and the denial is never reached.
//!
//! [`network_ownership::OwnershipFirst`] restores that order for `GetNetwork`, and only
//! for it: the rest of the ownership question (a network of this account that is gone, an
//! id this store cannot place) is decided in the handler, from the store where that answer
//! lives. Every other operation keeps the framework's order and its own refusals. The
//! denial it answers, and everything it delegates, carry the same response envelope as
//! every other response.
//!
//! ## Why this file refuses an id label
//!
//! `override_operation`'s third half. The ids this API addresses a bot and a user by are
//! modelled as digits with a length bound, and the recorded wire does not answer a label
//! outside that bound at the model's boundary: a label of digits is resolved like any other
//! id and gets the resource's own not-found class, while a label that is no id at all gets
//! this API's own bad-request refusal naming the member. [`resolved_id_label`] states that
//! rule and fronts every operation whose path label is such an id; everything it does not
//! take over is the framework's walk and the handler's answer, unchanged.
//!
//! ## Why this file turns a body down
//!
//! `override_operation`'s fifth half. This API validates a request's JSON BODY against the
//! operation's modelled input at a layer AHEAD of the code that owns its modelled errors, and
//! turns it down there — one status, one error code no model declares and one fixed sentence,
//! naming neither the member nor the value — while a value bound to the request URI stays the
//! service's own refusal. Which half a violated member belongs to is read off THAT operation's
//! input schema, so it cannot be decided in `override_refusal`, which is handed the violations
//! alone. [`request_body_door`] states that wire form, over the shared rule in
//! `service_common::front_door`, and every operation of this API that binds a member to its
//! body is served behind one.
//!
//! ## Why some refusals name no error shape of this model
//!
//! `override_operation`'s fourth half. This API names the error shape of most of what it
//! refuses — a network read of a deleted network is a typed `ForbiddenError`, a refused
//! member a typed `ValidationError` — but not the refusal the operations that name one bot
//! state for a bot they cannot report, nor the one a security-group read states for a group it
//! cannot report: those carry the status and
//! the sentence alone, so a client classifies them by status. [`untyped_refusal`] states that
//! wire form and [`untyped_bot_refusal`] and [`untyped_security_group_refusal`] state the status
//! each of those two refusals travels at; the
//! security-group one is served as the bare SENTENCE its wire carries rather than as a JSON
//! document ([`sentence_body`]). The refusal the `/tags/{arn}` surface states for an ARN it
//! cannot resolve names a code instead, the tag tier's own, which is no error shape of this
//! model either ([`untyped_tag_refusal`]). It is the REFUSAL that is untyped rather than one
//! operation's
//! answers, so each finishing step fronts every operation that states its own refusal and no
//! other; the status, the sentence and the whole walk stay the framework's and the
//! handler's. Every OTHER refusal of this service names its shape the way the framework
//! renders it.

pub mod finished_answer;

pub mod network_ownership;

pub mod resolved_id_label;

pub mod request_body_door;

pub mod response_envelope;

pub mod sentence_body;

pub mod untyped_bot_refusal;

pub mod untyped_refusal;

pub mod untyped_security_group_refusal;

pub mod untyped_tag_refusal;

/// This crate's HAND-AUTHORED type modules, whose `mod` lines cannot live in the generated
/// `types/mod.rs` because a model update rewrites that file from the model and lists only
/// the modules it rendered. See `src/ops/types_local/mod.rs`.
#[path = "ops/types_local/mod.rs"]
pub mod types_local;

use response_envelope::ResponseEnvelopeOperation;
use request_body_door::RequestBodyDoor;
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Operation, OperationRoutingTable, Refusal,
    Refused, Service,
};
use std::sync::Arc;

/// The `com-amazonaws-wickr-wickradminapi` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The wrapper every routed request is served through, which runs the routing table's
    /// own entry and answers it in this service's envelope (see [`response_envelope`]).
    /// Held in a field, built once, because `override_operation` hands back a reference to
    /// it.
    envelope: ResponseEnvelopeOperation,
    /// The ownership-first answer for `GetNetwork`, built once here and never per request.
    /// It holds the operation's TYPE only — no second operation instance and no second
    /// store — and fronts the same [`ResponseEnvelopeOperation`] every other request is
    /// served through, so a denial and a served read carry one envelope.
    get_network: network_ownership::OwnershipFirst<
        crate::ops::get_network::GetNetwork<Eng>,
        ResponseEnvelopeOperation,
    >,
    /// The untyped answer for `GetBot`, built once here and never per request. It holds no
    /// operation and no store: it runs the very routing-table entry every other request is
    /// served through and states the wire form of the one refusal that read names no error
    /// shape in (see [`untyped_bot_refusal`]), finishing it in the same response envelope as
    /// every other response — and it is itself fronted by the id-label refusal below, since
    /// the label that read addresses a bot by is one this API turns down itself.
    get_bot: resolved_id_label::ResolvedIdLabel<
        crate::ops::get_bot::GetBot<Eng>,
        finished_answer::FinishedOperation,
    >,
    /// The id-label refusal for `UpdateBot`, whose `botId` label is the same id under the
    /// same rule; its own answers carry this service's envelope and nothing else, and what it
    /// does not take over reaches that operation's request-body door, since an update carries
    /// a body as well as the label.
    update_bot: resolved_id_label::ResolvedIdLabel<
        crate::ops::update_bot::UpdateBot<Eng>,
        RequestBodyDoor,
    >,
    /// The id-label refusal for `DeleteBot`, the third operation addressing a bot by that
    /// label — and, like the read, the refusal it states for a bot it cannot report names no
    /// error shape, so its answers are finished the same way.
    delete_bot: resolved_id_label::ResolvedIdLabel<
        crate::ops::delete_bot::DeleteBot<Eng>,
        finished_answer::FinishedOperation,
    >,
    /// The id-label refusal for `GetUser`, whose `userId` label is the same kind of id, with
    /// the sentence the user resource states.
    get_user: resolved_id_label::ResolvedIdLabel<
        crate::ops::get_user::GetUser<Eng>,
        ResponseEnvelopeOperation,
    >,
    /// The id-label refusal for `ListDevicesForUser`, which addresses a user by that label.
    list_devices_for_user: resolved_id_label::ResolvedIdLabel<
        crate::ops::list_devices_for_user::ListDevicesForUser<Eng>,
        ResponseEnvelopeOperation,
    >,
    /// The id-label refusal for `BatchResetDevicesForUser`, the third operation addressing a
    /// user by that label, in front of that operation's own request-body door.
    batch_reset_devices_for_user: resolved_id_label::ResolvedIdLabel<
        crate::ops::batch_reset_devices_for_user::BatchResetDevicesForUser<Eng>,
        RequestBodyDoor,
    >,
    /// The untyped answer for `GetSecurityGroup`, built the same way and for the same
    /// reason, at the status that read's own refusal travels at (see
    /// [`untyped_security_group_refusal`]) — and served as the bare SENTENCE that one refusal
    /// carries on the wire rather than as a JSON document (see [`sentence_body`]).
    get_security_group: finished_answer::FinishedOperation,
    /// The finished answer for `ListTagsForResource`: the refusal the `/tags/{arn}` surface
    /// states for an ARN it cannot resolve names the tag tier's own not-found code, which is no
    /// error shape of this model either (see [`untyped_tag_refusal`]), and it is the refusal
    /// rather than one operation that carries it, so every operation of that surface that
    /// states it is finished the same way. The third, `TagResource`, states it behind its own
    /// request-body door and is finished there ([`body_doors`]).
    list_tags_for_resource: finished_answer::FinishedOperation,
    /// The same answer for `UntagResource`, the removal on the same surface, which takes
    /// its keys from the query and so carries no body door of its own.
    untag_resource: finished_answer::FinishedOperation,
    /// The request-body door of every operation that binds a member to its BODY, keyed by the
    /// routing key the protocol resolves — the layer in front of this API's own errors (see
    /// [`request_body_door`]). Each door delegates to the same envelope wrapper every other
    /// request is served through, so it holds no second operation and no second store.
    body_doors: OperationRoutingTable,
}

/// Put `Op`'s request-body door into `doors`, under that operation's modelled name.
///
/// One line per operation, so which operations are served behind the door is a LIST at the
/// one place that states it ([`body_doors`]) rather than a field per operation.
fn serve_behind_the_body_door<Op: Operation>(doors: &mut OperationRoutingTable) {
    doors.add_operation(
        Op::NAME,
        Box::new(RequestBodyDoor::serving::<Op>(
            Box::new(ResponseEnvelopeOperation::new()),
            response_envelope::enveloped,
        )),
    );
}

/// The same, for an operation whose answers are FINISHED by more than the response envelope:
/// `finish` is applied both to what the door itself refuses and to what the operation behind
/// it answered, so a refusal taken at either place leaves in one form.
fn serve_behind_the_finished_body_door<Op: Operation>(
    doors: &mut OperationRoutingTable,
    finish: finished_answer::Finish,
) {
    doors.add_operation(
        Op::NAME,
        Box::new(RequestBodyDoor::serving::<Op>(
            Box::new(finished_answer::FinishedOperation::new(finish)),
            finish,
        )),
    );
}

/// The request-body door of every operation of this API that carries a body.
///
/// The layer is the SERVICE's, not one operation's, so every operation whose input binds a
/// member to the body is served behind it — a door in front of an operation whose body the
/// model constrains in no way never has anything to refuse. The operations left out bind
/// every member they take to the request URI (a `@httpLabel`, a `@httpQuery`), which is the
/// half this layer does not judge.
fn body_doors<Eng: Send + Sync + 'static>() -> OperationRoutingTable {
    let mut doors = OperationRoutingTable::new();
    serve_behind_the_body_door::<crate::ops::batch_create_user::BatchCreateUser<Eng>>(&mut doors);
    serve_behind_the_body_door::<crate::ops::batch_delete_user::BatchDeleteUser<Eng>>(&mut doors);
    serve_behind_the_body_door::<crate::ops::batch_lookup_user_uname::BatchLookupUserUname<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<crate::ops::batch_reinvite_user::BatchReinviteUser<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<
        crate::ops::batch_toggle_user_suspend_status::BatchToggleUserSuspendStatus<Eng>,
    >(&mut doors);
    serve_behind_the_body_door::<crate::ops::create_bot::CreateBot<Eng>>(&mut doors);
    serve_behind_the_body_door::<crate::ops::create_data_retention_bot::CreateDataRetentionBot<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<
        crate::ops::create_data_retention_bot_challenge::CreateDataRetentionBotChallenge<Eng>,
    >(&mut doors);
    serve_behind_the_body_door::<crate::ops::create_network::CreateNetwork<Eng>>(&mut doors);
    serve_behind_the_body_door::<crate::ops::create_security_group::CreateSecurityGroup<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<
        crate::ops::put_serverless_data_retention_resources::PutServerlessDataRetentionResources<Eng>,
    >(&mut doors);
    serve_behind_the_body_door::<crate::ops::register_oidc_config::RegisterOidcConfig<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<crate::ops::register_oidc_config_test::RegisterOidcConfigTest<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<crate::ops::register_opentdf_config::RegisterOpentdfConfig<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<
        crate::ops::register_serverless_data_retention_portfolio::RegisterServerlessDataRetentionPortfolio<Eng>,
    >(&mut doors);
    serve_behind_the_body_door::<
        crate::ops::start_serverless_data_retention_bot_device::StartServerlessDataRetentionBotDevice<Eng>,
    >(&mut doors);
    serve_behind_the_body_door::<
        crate::ops::stop_data_retention_bot_device::StopDataRetentionBotDevice<Eng>,
    >(&mut doors);
    // The one door whose operation is finished by more than the envelope: the refusal this
    // write states for an ARN the tag surface cannot resolve names the tag tier's own not-found
    // code, exactly as the other two operations of that surface state it.
    serve_behind_the_finished_body_door::<crate::ops::tag_resource::TagResource<Eng>>(
        &mut doors,
        finished_tag_surface_answer,
    );
    serve_behind_the_body_door::<crate::ops::update_data_retention::UpdateDataRetention<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<crate::ops::update_guest_user::UpdateGuestUser<Eng>>(&mut doors);
    serve_behind_the_body_door::<crate::ops::update_network::UpdateNetwork<Eng>>(&mut doors);
    serve_behind_the_body_door::<crate::ops::update_network_settings::UpdateNetworkSettings<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<crate::ops::update_security_group::UpdateSecurityGroup<Eng>>(
        &mut doors,
    );
    serve_behind_the_body_door::<crate::ops::update_user::UpdateUser<Eng>>(&mut doors);
    doors
}

/// How the answers of the two operations that name ONE bot are finished: the refusal each
/// states for a bot it cannot report names no error shape
/// ([`untyped_bot_refusal`]), and then every answer carries this
/// service's response envelope — in that order, because the envelope's entity tag is a
/// function of the bytes the client receives.
fn finished_bot_read(
    resp: aws_smithy_runtime_api::http::Response,
) -> aws_smithy_runtime_api::http::Response {
    response_envelope::enveloped(untyped_refusal::untyped(
        resp,
        untyped_bot_refusal::GONE_BOT_STATUS,
    ))
}

/// How `GetSecurityGroup`'s answers are finished: its one refusal of a group it cannot report
/// names no error shape and is served as the bare sentence it carries on the wire, and then
/// every answer carries this service's response envelope.
fn finished_security_group_read(
    resp: aws_smithy_runtime_api::http::Response,
) -> aws_smithy_runtime_api::http::Response {
    let status = untyped_security_group_refusal::REFUSED_SECURITY_GROUP_READ_STATUS;
    response_envelope::enveloped(sentence_body::as_sentence(
        untyped_refusal::untyped(resp, status),
        status,
        crate::state::SECURITY_GROUP_READ_REFUSED_MESSAGE,
    ))
}

/// How the answers of the three operations of the `/tags/{arn}` surface are finished: the
/// refusal each states for an ARN it cannot resolve names the tag tier's own not-found code
/// rather than the shape the model declares for that status ([`untyped_tag_refusal`]), and then
/// every answer carries this service's response envelope — in that order, because the
/// envelope's entity tag is a function of the bytes the client receives.
fn finished_tag_surface_answer(
    resp: aws_smithy_runtime_api::http::Response,
) -> aws_smithy_runtime_api::http::Response {
    response_envelope::enveloped(untyped_tag_refusal::tag_surface_refusal(resp))
}

/// The member a bot operation's path label names the bot by, as a violation of its modelled
/// shape names it.
const BOT_ID_LABEL: &str = "botId";

/// The member a user operation's path label names the user by.
const USER_ID_LABEL: &str = "userId";

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
            envelope: ResponseEnvelopeOperation::new(),
            get_network: network_ownership::OwnershipFirst::new(ResponseEnvelopeOperation::new()),
            get_bot: resolved_id_label::ResolvedIdLabel::new(
                finished_answer::FinishedOperation::new(finished_bot_read),
                BOT_ID_LABEL,
                crate::state::BOT_GONE_MESSAGE,
                finished_bot_read,
            ),
            update_bot: resolved_id_label::ResolvedIdLabel::new(
                RequestBodyDoor::serving::<crate::ops::update_bot::UpdateBot<
                    ::engine::InMemoryEngine,
                >>(
                    Box::new(ResponseEnvelopeOperation::new()),
                    response_envelope::enveloped,
                ),
                BOT_ID_LABEL,
                crate::state::BOT_GONE_MESSAGE,
                response_envelope::enveloped,
            ),
            delete_bot: resolved_id_label::ResolvedIdLabel::new(
                finished_answer::FinishedOperation::new(finished_bot_read),
                BOT_ID_LABEL,
                crate::state::BOT_GONE_MESSAGE,
                finished_bot_read,
            ),
            get_user: resolved_id_label::ResolvedIdLabel::new(
                ResponseEnvelopeOperation::new(),
                USER_ID_LABEL,
                crate::state::USER_GONE_MESSAGE,
                response_envelope::enveloped,
            ),
            list_devices_for_user: resolved_id_label::ResolvedIdLabel::new(
                ResponseEnvelopeOperation::new(),
                USER_ID_LABEL,
                crate::state::USER_GONE_MESSAGE,
                response_envelope::enveloped,
            ),
            batch_reset_devices_for_user: resolved_id_label::ResolvedIdLabel::new(
                RequestBodyDoor::serving::<
                    crate::ops::batch_reset_devices_for_user::BatchResetDevicesForUser<
                        ::engine::InMemoryEngine,
                    >,
                >(
                    Box::new(ResponseEnvelopeOperation::new()),
                    response_envelope::enveloped,
                ),
                USER_ID_LABEL,
                crate::state::USER_GONE_MESSAGE,
                response_envelope::enveloped,
            ),
            get_security_group: finished_answer::FinishedOperation::new(
                finished_security_group_read,
            ),
            list_tags_for_resource: finished_answer::FinishedOperation::new(
                finished_tag_surface_answer,
            ),
            untag_resource: finished_answer::FinishedOperation::new(finished_tag_surface_answer),
            body_doors: body_doors::<::engine::InMemoryEngine>(),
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
        // Every request the generated routing table can serve is served through the
        // envelope wrapper, which delegates to that same routing-table entry and then puts
        // this service's response envelope on what it answered (see
        // [`response_envelope`]). Routing stays the model's: a request the table cannot
        // serve is declined here, so the framework answers it as the unroutable request it
        // is — through `override_routing_error` below, which puts the same envelope on it.
        let definition: &dyn ErasedServiceDefinition = &self.entry;
        if !service_common::response_media_type::routes(definition, req) {
            return None;
        }
        // `GetNetwork` is served through the ownership-first answer in front of that
        // wrapper: this API denies a `networkId` it cannot own before it judges the label's
        // shape, which is the reverse of the framework's own order (validate, then
        // dispatch). Every other operation reaches the wrapper directly, so their refusals
        // are each their own operation's contract.
        let key = self.entry.protocol().routing_key(req).ok()?;
        if key == <crate::ops::get_network::GetNetwork<Eng> as Operation>::NAME {
            return Some(&self.get_network as _);
        }
        // `GetBot` is served through the untyped answer, because the refusal it states for a
        // bot it cannot report names no error shape on this API's wire. It delegates to the
        // same wrapper everything else reaches, so the walk, the status and the sentence stay
        // the framework's and the handler's.
        if key == <crate::ops::get_bot::GetBot<Eng> as Operation>::NAME {
            return Some(&self.get_bot as _);
        }
        // Every other operation whose path label is one of this API's resource ids is served
        // through the same id-label refusal, because that refusal is the service's own
        // wherever the label appears (see `resolved_id_label`); what it does not take over
        // reaches the envelope wrapper unchanged.
        if key == <crate::ops::update_bot::UpdateBot<Eng> as Operation>::NAME {
            return Some(&self.update_bot as _);
        }
        if key == <crate::ops::delete_bot::DeleteBot<Eng> as Operation>::NAME {
            return Some(&self.delete_bot as _);
        }
        if key == <crate::ops::get_user::GetUser<Eng> as Operation>::NAME {
            return Some(&self.get_user as _);
        }
        if key == <crate::ops::list_devices_for_user::ListDevicesForUser<Eng> as Operation>::NAME {
            return Some(&self.list_devices_for_user as _);
        }
        if key
            == <crate::ops::batch_reset_devices_for_user::BatchResetDevicesForUser<Eng> as Operation>::NAME
        {
            return Some(&self.batch_reset_devices_for_user as _);
        }
        // `GetSecurityGroup` is served through the untyped answer for the same reason, at its
        // own status: the refusal it states for a group it cannot report names no error shape
        // either — and that one refusal is served as the bare sentence it carries.
        if key == <crate::ops::get_security_group::GetSecurityGroup<Eng> as Operation>::NAME {
            return Some(&self.get_security_group as _);
        }
        // The two operations of the `/tags/{arn}` surface that carry no request body are
        // served through the finished answer, because the refusal that surface states for an
        // ARN it cannot resolve names the tag tier's own not-found code on this API's wire
        // rather than the shape the model declares for that status. The third, `TagResource`,
        // states the same refusal behind its own request-body door, which is finished the same
        // way ([`body_doors`]).
        if key
            == <crate::ops::list_tags_for_resource::ListTagsForResource<Eng> as Operation>::NAME
        {
            return Some(&self.list_tags_for_resource as _);
        }
        if key == <crate::ops::untag_resource::UntagResource<Eng> as Operation>::NAME {
            return Some(&self.untag_resource as _);
        }
        // Every operation that carries a request BODY is served behind this API's
        // request-body layer, which turns down a body the model does not accept before the
        // service's own errors are reached (see [`request_body_door`]); a body the model
        // accepts reaches the same envelope wrapper every other request does.
        if let Some(door) = self.body_doors.get(key) {
            return Some(door);
        }
        Some(&self.envelope as _)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // This service names a request that failed the model's own rules
        // `ValidationError` — the shape every operation declares for "one or more
        // fields in the request failed validation" — rather than the framework's
        // generic `ValidationException`, so a client branching on the Wickr error
        // code sees one code whether the value was refused at the boundary (a
        // `networkId` that is not 8 digits) or by a handler (a `networkName`
        // longer than the 20 characters the model documents). The HTTP status of a
        // boundary refusal stays with the protocol (400); only a handler-returned
        // `ValidationError` carries the modelled 422.
        //
        // `GetNetwork` never reaches this seam for its path label: that operation
        // resolves ownership of the label first and denies it, which is why it is
        // served through `network_ownership::OwnershipFirst` above. An operation
        // whose path label is a resource id reaches it only when something ELSE in
        // the request broke a modelled rule too: the label on its own is the
        // service's own refusal (`resolved_id_label`).
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: "ValidationError".to_string(),
                message: format!(
                    "{} validation error{} detected: {}",
                    violations.len(),
                    if violations.len() == 1 { "" } else { "s" },
                    violations
                        .iter()
                        .map(|violation| violation.path.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            }),
            // An authentication refusal is not a field-level validation failure,
            // so it keeps the framework's wording.
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated routing table
        // resolved it. The entry's own protocol-correct rendering is kept, word for word
        // and status for status; only this service's response envelope is put on it (see
        // [`response_envelope`]).
        let definition: &dyn ErasedServiceDefinition = &self.entry;
        Some(response_envelope::enveloped(
            definition.routing_error_response(req),
        ))
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. It is handed the failure ALONE, with no request to resolve an
        // envelope from, so the one variant the router raises here is rebuilt, rendered in
        // the JSON pre-dispatch envelope and answered with this service's response
        // envelope on it; every other variant declines to `None`, keeping the framework's
        // own rendering of a failure that cannot be rebuilt rather than losing what it
        // said. That rebuild is `service_common`'s, not restated here.
        service_common::response_media_type::reannounced_framework_error(
            response_envelope::RESPONSE_MEDIA_TYPE,
            error,
        )
        .map(response_envelope::enveloped)
    }
}
