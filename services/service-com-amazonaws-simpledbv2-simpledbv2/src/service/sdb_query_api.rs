// SPDX-License-Identifier: CC0-1.0

//! The Amazon SimpleDB 2009-04-15 AWS Query API, served on this endpoint beside the v2
//! export operations.
//!
//! # Why this surface lives here
//!
//! The `sdb` endpoint publishes TWO APIs. The v2 export operations are modelled
//! (`smithy_query(query="digest")` reports `restJson1` and three operations bound to
//! `/v2/*`), and the Amazon SimpleDB 2009-04-15 API is not modelled in this repo at all:
//! it is an AWS Query API served on `"/"` as a form-encoded request carrying
//! `Action=<action>&Version=2009-04-15` plus that action's parameters. Both are addressed
//! with the same `aws.api#service` endpoint prefix and the same `aws.auth#sigv4` signing
//! name (`sdb`), so one service claims both and the request's own shape decides which API
//! it is: a request on `"/"` that states this API — by the endpoint its routing key names,
//! or, where nothing in it names a service, by this API's own `Version` or one of its own
//! actions — is this one, however it spells the `Action` field or whether it carries one at
//! all.
//!
//! Nothing in the generated routing table can name such a request — the table is keyed by
//! the modelled `method + URI`, and `POST /` matches none of the three — so it is routed
//! through [`smithy_server_runtime::Service::override_operation`], the one seam that sees
//! the request BODY before the model's routing key is resolved.
//!
//! The 2009-04-15 API is signed with Signature Version 2, which carries the caller's
//! credential among the form fields rather than in an `Authorization` header, so one of
//! its requests names no service in any tier the framework resolves a routing key from —
//! and a client pointed at this emulator reaches it on a loopback address, which names
//! none either. Such a request is claimed by the query wire form it addresses
//! ([`::service_common::query_wire_form`]) and then decided here: the form is shared by
//! every AWS Query API, so [`addresses_query_api`] admits only a request whose `Action`
//! and `Version` state THIS API.
//!
//! A request is authenticated under the scheme it PRESENTS. One presenting SigV4 is
//! verified by the router, as every modelled operation of this service is
//! ([`QUERY_API_AUTH_SCHEMES`]); one presenting the Signature Version 2 this API publishes
//! — whose credential the router's authenticator cannot see, because it travels in the
//! request's own parameters — is verified by [`signature_version_2`], the surface that
//! serves it. Either way the refusal is this API's own error document: the surface states
//! the one it verified itself, and [`framework_refusal`] states the one the ROUTER verified,
//! which would otherwise be rendered in the modelled surface's JSON envelope.
//!
//! # What is served
//!
//! The domain surface and the attribute surface, each from the ONE store the export
//! operations read ([`crate::state::simpledb_domains`]), so a domain `CreateDomain`
//! makes is a domain `StartDomainExport` resolves and the items `PutAttributes` writes
//! are the items an export of that domain counts:
//!
//! * `CreateDomain` — creates the domain, and is idempotent on a name the account
//!   already holds;
//! * `DeleteDomain` — removes the domain and its items, and is a no-op on a name the
//!   account does not hold;
//! * `ListDomains` — pages through the names the account holds;
//! * `DomainMetadata` — reports one domain's counts and sizes, computed from its items;
//! * `PutAttributes` — writes one item's attribute name-value pairs, replacing or adding
//!   per pair, under the request's `Expected` conditions;
//! * `GetAttributes` — reports one item's pairs, optionally filtered to named
//!   attributes;
//! * `DeleteAttributes` — deletes pairs, whole attributes, or the whole item, under the
//!   same `Expected` conditions.
//!
//! [`UNSERVED_ACTIONS`] are the remaining actions of the same API. Each is answered
//! `501` rather than with a success or with `InvalidAction`: the action does exist on
//! this endpoint, so naming it invalid would be a false statement about the service,
//! while a `200` would report an interaction nothing performed. Each is its own gap, to
//! be implemented against its own recorded behaviour — `Select` needs the API's query
//! language, and the two `Batch*` actions need the multi-item envelope.

use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use envelope::QueryApiError;
use parameters::QueryParameters;

/// The domain actions: `CreateDomain`, `DeleteDomain`, `ListDomains`, `DomainMetadata`.
pub mod domains;

/// The documents this API answers in, and the refusals it states.
pub mod envelope;

/// The document a refusal the FRAMEWORK raised for a request of this API is stated in.
pub mod framework_refusal;

/// The item actions: `PutAttributes`, `GetAttributes`, `DeleteAttributes`.
pub mod items;

/// The parameters of one request, read off the form it arrived in.
pub mod parameters;

/// The Signature Version 2 this API publishes, and the surface that verifies it.
pub mod signature_version_2;

/// The API version this surface serves, as its requests name it.
pub const API_VERSION: &str = "2009-04-15";

/// The parameter naming the action a request calls.
const ACTION_PARAMETER: &str = "Action";

/// The parameter naming the API version a request is for.
const VERSION_PARAMETER: &str = "Version";

/// The parameter naming the domain an action is about.
pub const DOMAIN_NAME_PARAMETER: &str = "DomainName";

/// The parameter naming the item an action is about.
pub const ITEM_NAME_PARAMETER: &str = "ItemName";

/// The actions of this API this emulator does not serve yet. See the module docs for why
/// each is a `501` rather than a success or an `InvalidAction`.
pub const UNSERVED_ACTIONS: &[&str] = &["BatchDeleteAttributes", "BatchPutAttributes", "Select"];

/// The auth schemes the router verifies a request to this surface under: SigV4, the one
/// scheme this router holds an authenticator for, exactly as every modelled operation of
/// this service is verified. This surface is NOT a modelled operation, so there is no
/// modelled operation for the router to read schemes off; without this the router would
/// find no scheme for such a request and could not verify the credential it carries.
///
/// It is the scheme of a request that PRESENTS SigV4. Amazon SimpleDB 2009-04-15 publishes
/// Signature Version 2, whose credential travels in the request's own parameters where no
/// authenticator of the router can see it; such a request is served — and its signature
/// verified — by [`signature_version_2::SignatureVersion2Surface`] instead.
const QUERY_API_AUTH_SCHEMES: &[&str] = &[::emulator_server::aws_credentials::SIGV4_SCHEME];

/// Whether `req` addresses this API: a request on the endpoint's ROOT PATH that states this
/// API.
///
/// One signal for WHERE, and it is the PATH. The AWS Query API is addressed on the
/// endpoint's root path — that path is part of the wire form every request of this
/// protocol arrives in, which is what [`::service_common::query_wire_form`] claims one by
/// — while every modelled operation of this service is addressed on a route of its own,
/// bound by its own `@http` trait. So a
/// request addressed to any other path is NOT this API's, whatever its parameters go on to
/// name: the route is the modelled operation's, the operation bound to it is the one that
/// answers it, and nothing a caller puts in the request's body or query string moves a
/// request off the route it was sent to. The parameters are read for WHICH API, never for
/// where: a client chooses the body a modelled route receives, and a request carrying no
/// body at all has its parameters read from its query string
/// ([`parameters::QueryParameters::of`]), so a parameter was never evidence that a request
/// on a modelled route was meant for this surface.
///
/// One signal for WHOSE, and only where it is needed. A request whose routing key NAMES
/// this endpoint is this endpoint's however it spells its action: this endpoint carries this
/// API beside the modelled operations, so an action neither of them has is this API's own
/// `InvalidAction` to state, and an action it names NONE of is this API's own
/// `MissingAction` ([`envelope::missing_action`]) — the action is read for WHICH API a
/// request is for, never for WHETHER it is a request of this wire at all, so a request of
/// this wire is answered in this wire's document whichever of those two it is owed. A request
/// that names NO service is claimed by the query wire form alone (see
/// [`crate::service::EmulatedService::can_handle`]), and that form is shared by every AWS
/// Query API, so such a request is this API's only when it states this API POSITIVELY: its
/// own `Version`, or an `Action` this API publishes ([`published_action`]). Another API's
/// request is therefore never taken from it, whatever form it shares with this one — and a
/// request that states neither states no API of this endpoint's, so it is not claimed here.
pub fn addresses_query_api(req: &RtRequest) -> bool {
    if !addresses_the_root_path(req) {
        return false;
    }
    if !::service_common::query_wire_form::names_no_service(req) {
        return true;
    }
    let parameters = QueryParameters::of(req);
    if parameters.value(VERSION_PARAMETER) == Some(API_VERSION) {
        return true;
    }
    named_action(&parameters).is_some_and(|action| published_action(action).is_some())
}

/// Whether `req` is addressed to the endpoint's ROOT PATH, the path this API is served on.
///
/// "The root path" is read exactly as the shared query wire form reads it
/// ([`::service_common::query_wire_form`]): a path made of separators alone is the root, so
/// a client that writes it with a redundant separator addresses the root too, and the two
/// claims this surface is reached through cannot disagree about where it lives. The URI a
/// request reaches this seam as may be absolute and may carry a query string, so the path
/// is taken off it with the shared reader rather than compared whole.
fn addresses_the_root_path(req: &RtRequest) -> bool {
    ::service_common::uri_path(req.uri())
        .trim_matches('/')
        .is_empty()
}

/// The `Action` the request names, trimmed, or `None` when it names none — including a
/// request that carries the parameter with no characters, which names no action
/// ([`parameters::states_nothing`]).
fn named_action(parameters: &QueryParameters) -> Option<&str> {
    parameters.stated(ACTION_PARAMETER)
}

/// The action of THIS API that `action` names, in this crate's own spelling, or `None`
/// when this API publishes no such action.
///
/// The one membership test over the two lists this API publishes — the actions it serves
/// and the actions it answers `501` for — so what counts as "an action of this API" cannot
/// be read two ways by the claim and by the audit record.
pub fn published_action(action: &str) -> Option<&'static str> {
    SERVED_ACTIONS
        .iter()
        .chain(UNSERVED_ACTIONS)
        .find(|known| **known == action)
        .copied()
}

/// The Amazon SimpleDB 2009-04-15 API, as the one [`ErasedOperation`] the service holds
/// for it.
///
/// Owns the shared engine exactly as a generated operation does, so every answer is
/// computed from the SAME per-service store the v2 export handlers read and write.
pub struct SimpleDbQueryApi<Eng> {
    engine: Arc<Eng>,
}

impl<Eng> SimpleDbQueryApi<Eng> {
    /// Build this surface from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for SimpleDbQueryApi<Eng> {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move { self.serve(req, ctx) })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        Some(QUERY_API_AUTH_SCHEMES)
    }
}

impl<Eng: Send + Sync + 'static> SimpleDbQueryApi<Eng> {
    /// Serve one request to this API: the `Action` field names the action, and that
    /// action's own handler answers it from this service's store.
    ///
    /// ONE instant answers the whole request, and ONE request id names it in both the
    /// document and the response header.
    pub fn serve(&self, req: &RtRequest, ctx: &OperationContext<'_>) -> RtResponse {
        let request_id = ::service_common::query_error_envelope::new_request_id();
        let parameters = QueryParameters::of(req);
        let now = SystemTime::now();
        let action = named_action(&parameters).unwrap_or_default();
        let served = self.answer(action, &parameters, now, &request_id);
        match served {
            Ok(response) => {
                audit(ctx, action, "served");
                response
            }
            Err(refusal) => {
                audit(ctx, action, refusal.code);
                envelope::error_response(&refusal, &request_id)
            }
        }
    }

    /// The answer for `action`, or the refusal that stands in its place.
    ///
    /// A request that names NO action is refused for that before anything else: there is no
    /// call to judge, so what the caller has to supply is the action
    /// ([`envelope::missing_action`]).
    ///
    /// The version is checked next and for every action: a request naming a version no
    /// Amazon SimpleDB API declares is for an API this endpoint does not serve, whatever
    /// action it goes on to name. A request naming NO version has stated nothing to
    /// disagree with and is served as this API's own version, which is the only one here —
    /// and a request carrying the parameter with no characters names none either
    /// ([`parameters::states_nothing`]), so it is served exactly as one that left it out.
    fn answer(
        &self,
        action: &str,
        parameters: &QueryParameters,
        now: SystemTime,
        request_id: &str,
    ) -> Result<RtResponse, QueryApiError> {
        if action.is_empty() {
            return Err(envelope::missing_action());
        }
        if let Some(version) = parameters.stated(VERSION_PARAMETER) {
            if version != API_VERSION {
                return Err(envelope::no_such_version(version));
            }
        }
        if let Some(served) = ServedAction::of(action) {
            return self.dispatch(served, parameters, now, request_id);
        }
        match UNSERVED_ACTIONS.iter().find(|known| **known == action) {
            Some(unserved) => Err(envelope::not_implemented(unserved)),
            None => Err(envelope::invalid_action(action)),
        }
    }

    /// The handler that answers one action this surface serves.
    ///
    /// Exhaustive over [`ServedAction`], so a row added to [`SERVED_DISPATCH`] is served
    /// only once this match names the handler for it: what the catalogue publishes as
    /// served and what the dispatch answers are the same set by construction.
    fn dispatch(
        &self,
        action: ServedAction,
        parameters: &QueryParameters,
        now: SystemTime,
        request_id: &str,
    ) -> Result<RtResponse, QueryApiError> {
        match action {
            ServedAction::CreateDomain => self.create_domain(parameters, request_id),
            ServedAction::DeleteAttributes => self.delete_attributes(parameters, now, request_id),
            ServedAction::DeleteDomain => self.delete_domain(parameters, request_id),
            ServedAction::DomainMetadata => self.domain_metadata(parameters, request_id),
            ServedAction::GetAttributes => self.get_attributes(parameters, request_id),
            ServedAction::ListDomains => self.list_domains(parameters, request_id),
            ServedAction::PutAttributes => self.put_attributes(parameters, now, request_id),
        }
    }

    /// This service's store, or the refusal to send when the engine this surface was
    /// built over does not hold one.
    ///
    /// An engine without this service's store is "nobody wired that engine up", not a
    /// request failure: it is the server's own, so it is stated as one rather than as a
    /// fabricated success.
    fn store(
        &self,
    ) -> Result<
        ::engine::ServiceState<crate::state::ComAmazonawsSimpledbv2Simpledbv2State>,
        QueryApiError,
    > {
        crate::state::service_state(&*self.engine).ok_or_else(envelope::internal_error)
    }
}

/// The `DomainName` the request names, refusing a parameter that is absent or that this
/// API does not admit — the one reader every action that takes a domain goes through, so
/// no two of them judge a domain name differently.
pub fn required_domain_name(parameters: &QueryParameters) -> Result<&str, QueryApiError> {
    let value = parameters
        .value(DOMAIN_NAME_PARAMETER)
        .ok_or_else(|| envelope::missing_parameter(DOMAIN_NAME_PARAMETER))?;
    match domain_name_refusal(value) {
        Some(refusal) => Err(refusal),
        None => Ok(value),
    }
}

/// Why this API does not admit `value` as a domain name, or `None` when it does.
///
/// The rule is Amazon SimpleDB's documented domain-name syntax, stated once in
/// [`crate::state::simpledb_domains::domain_name_violation`] and shared with the v2
/// export operations, so neither surface admits a name the other refuses. WHICH clause
/// the value missed is not read here, only that one was: the sentence THIS API publishes
/// for an invalid `DomainName` states the whole rule whichever clause was missed, and the
/// clause-specific sentence is the v2 operations' own
/// ([`crate::state::domain_name_rejection`]).
fn domain_name_refusal(value: &str) -> Option<QueryApiError> {
    crate::state::simpledb_domains::domain_name_violation(value)
        .is_some()
        .then(|| {
            envelope::invalid_parameter_value(
                DOMAIN_NAME_PARAMETER,
                value,
                &format!(
                    "{DOMAIN_NAME_PARAMETER} must be between {min} and {max} characters long \
                     and may contain only a-z, A-Z, 0-9, '_', '-' and '.'.",
                    min = crate::state::simpledb_domains::MIN_DOMAIN_NAME_LEN,
                    max = crate::state::simpledb_domains::MAX_DOMAIN_NAME_LEN,
                ),
            )
        })
}

/// The `ItemName` the request names, refusing a parameter that is absent or longer than
/// this API admits.
pub fn required_item_name(parameters: &QueryParameters) -> Result<&str, QueryApiError> {
    let value = parameters
        .value(ITEM_NAME_PARAMETER)
        .ok_or_else(|| envelope::missing_parameter(ITEM_NAME_PARAMETER))?;
    within_text_bound(ITEM_NAME_PARAMETER, value)?;
    Ok(value)
}

/// Refuse `value` for `parameter` when it is longer than the bytes this API admits for an
/// item name, an attribute name or an attribute value.
///
/// Amazon SimpleDB documents 1024 bytes for each of the three, and states the refusal
/// against the maximum the value exceeded.
pub fn within_text_bound(parameter: &str, value: &str) -> Result<(), QueryApiError> {
    if value.len() > crate::state::simpledb_domains::MAX_TEXT_BYTES {
        return Err(envelope::invalid_parameter_value(
            parameter,
            value,
            &format!(
                "Value exceeds maximum length of {}.",
                crate::state::simpledb_domains::MAX_TEXT_BYTES
            ),
        ));
    }
    Ok(())
}

/// How a refusal the STORE raised is worded on this wire.
///
/// The store states what it refused structurally ([`crate::state::simpledb_domains::WriteRefusal`]);
/// the sentence is this module's, so one refusal cannot be worded two ways by the two
/// actions that can raise it.
pub fn write_refusal(refusal: crate::state::simpledb_domains::WriteRefusal) -> QueryApiError {
    use crate::state::simpledb_domains::WriteRefusal;
    match refusal {
        WriteRefusal::NoSuchDomain => envelope::no_such_domain(),
        WriteRefusal::ItemAttributesExceeded => envelope::number_item_attributes_exceeded(),
        WriteRefusal::DomainBytesExceeded => envelope::number_domain_bytes_exceeded(),
    }
}

/// Audit record for one call on this surface: which action was asked for, and how it
/// ended.
///
/// Emitted at INFO so it survives the emulator's default log filtering. Only the action
/// — one of this crate's own literals — the outcome and the caller's access-key id go in:
/// no domain name, no item name and no attribute text, so nothing a caller sent can
/// forge a line of this record. A request that named an action this API does not publish is
/// recorded as an unknown one, and one that named none at all as none, so neither is written
/// to a log line verbatim and the two are still told apart.
fn audit(ctx: &OperationContext<'_>, action: &str, outcome: &str) {
    let action = match published_action(action) {
        Some(published) => published,
        None if action.is_empty() => "<none>",
        None => "<unknown>",
    };
    ::tracing::info!(
        audit = true,
        operation = "SimpleDB2009-04-15",
        action,
        outcome,
        caller_akid = %::engine::extract_akid(&ctx.parts().headers),
        "SimpleDB {action} {outcome}"
    );
}

/// One action this surface serves, naming the handler that answers it.
///
/// The name a request calls it by is paired with it in [`SERVED_DISPATCH`] and nowhere
/// else, and the dispatch ([`SimpleDbQueryApi::dispatch`]) is exhaustive over this enum: a
/// served action therefore has exactly one spelling, which is the one the claim
/// ([`addresses_query_api`]) and the audit record ([`audit`]) read it by too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServedAction {
    CreateDomain,
    DeleteAttributes,
    DeleteDomain,
    DomainMetadata,
    GetAttributes,
    ListDomains,
    PutAttributes,
}

impl ServedAction {
    /// The served action `action` names, or `None` when this surface serves no such action.
    fn of(action: &str) -> Option<Self> {
        SERVED_DISPATCH
            .iter()
            .find(|(name, _)| *name == action)
            .map(|(_, served)| *served)
    }
}

/// The actions this surface serves, each paired with the handler that answers it: the ONE
/// place a served action's name is written.
///
/// Both the dispatch and the published catalogue ([`SERVED_ACTIONS`]) are read off this
/// table, so an action cannot be served by one and unknown to the other — the drift that
/// would leave a request naming only that action unclaimed and its audit line anonymous.
/// Ordered by name, which is the order [`SERVED_ACTIONS`] publishes.
const SERVED_DISPATCH: &[(&str, ServedAction)] = &[
    ("CreateDomain", ServedAction::CreateDomain),
    ("DeleteAttributes", ServedAction::DeleteAttributes),
    ("DeleteDomain", ServedAction::DeleteDomain),
    ("DomainMetadata", ServedAction::DomainMetadata),
    ("GetAttributes", ServedAction::GetAttributes),
    ("ListDomains", ServedAction::ListDomains),
    ("PutAttributes", ServedAction::PutAttributes),
];

/// The actions this surface serves, in the spelling its own handlers are named for.
///
/// Read off [`SERVED_DISPATCH`], the table the dispatch answers from, so this catalogue IS
/// the set of actions that surface serves rather than a second copy of it. It is the
/// vocabulary [`audit`] reports an action by, so a caller-supplied `Action` is never
/// written to a log line verbatim.
pub const SERVED_ACTIONS: &[&str] = &SERVED_ACTION_NAMES;

/// The names of [`SERVED_DISPATCH`], read off it at compile time.
const SERVED_ACTION_NAMES: [&str; SERVED_DISPATCH.len()] = served_action_names();

/// Every name [`SERVED_DISPATCH`] pairs a handler with, in the table's own order.
const fn served_action_names() -> [&'static str; SERVED_DISPATCH.len()] {
    let mut names = [""; SERVED_DISPATCH.len()];
    let mut index = 0;
    while index < names.len() {
        names[index] = SERVED_DISPATCH[index].0;
        index += 1;
    }
    names
}
