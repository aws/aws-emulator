// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-appintegrations-amazonappintegrationservice service.
//!
//! Besides the state struct itself this module holds the helpers the application,
//! event-integration and data-integration handlers share, so the operation files agree on
//! one implementation of each instead of carrying a copy apiece that can drift apart:
//!
//! - the SPELLINGS — ARN construction, identifier resolution (the taggable-ARN one
//!   included, which the tag read and the tag writes both derive from), the request's
//!   region, the not-found wording and the other refusal sentences, the
//!   record-to-modelled-shape conversions, and the list page size and cursor codec;
//! - the request-validation rules a write path applies before it persists anything: an
//!   application's authentication setting, an association's execution configuration, the
//!   schedule carried inside or beside one, and a data integration's source;
//! - the uniqueness predicates that decide when the identity a write asks for is already
//!   taken, and the derived-member rules (the `ApplicationType` an update leaves behind) a
//!   write re-derives a stored member through;
//! - the `ClientToken` index halves — the bound every caller-keyed index is written
//!   through, and the read that resolves a replay against the resource it minted;
//! - the member-by-member `SameValue` comparison an update tells a member that CHANGED
//!   from one re-sent exactly as stored with.
//!
//! The rules belong in that census as much as the spellings do: each is the single home of
//! something two or more handlers apply, which is the property this list enumerates, and
//! the doc printed above each one names the handlers it serves.

use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

/// What a CLIENT SERVICE associating an APPLICATION puts in place: the association this service
/// holds for it. Its own file, because it is one of the two seams another service reaches this
/// store through.
pub mod client_application_associations;
/// What a CLIENT SERVICE pointed at a DATA INTEGRATION asks this service about it: whether the
/// identifier it was handed names one at all. Its own file, because it is the seam a client
/// service RESOLVES a data integration through — reading only, writing nothing.
pub mod client_data_integrations;
/// What a CLIENT SERVICE associating an event integration puts in place: the association this
/// service holds for it and the managed EventBridge rule it runs on. Its own file, because it
/// is the one seam another service reaches this store through.
pub mod client_event_associations;
/// The identity this service's own cross-service calls present, which is what makes the rule
/// above a MANAGED one.
pub mod service_principal_call;

/// The secret one store's page cursors are authenticated under, from the shared
/// continuation-token module every service of this workspace tells an issued token from a
/// caller-assembled one with.
pub use ::service_common::page_tokens::PageTokenKey;

use crate::ops::types::{
    ApplicationAssociationSummary, ApplicationConfig, ApplicationSourceConfig, ApplicationSummary,
    AuthConfig, ContactHandling, DataIntegrationAssociationSummary, DataIntegrationSummary,
    EventFilter, EventIntegration, EventIntegrationAssociation, ExecutionConfiguration,
    ExternalUrlConfig, FileConfiguration, IframeConfig, OnDemandConfiguration, Publication,
    ScheduleConfiguration, Subscription,
};

/// The region an emulated request is treated as having been made in when its
/// SigV4 credential scope does not name one (an unsigned or anonymous request).
pub const DEFAULT_REGION: &str = "us-east-1";

/// The `arnNamespace` / `endpointPrefix` this service's ARNs carry, from the
/// model's `aws.api#service` trait (`smithy_query(query="service_info")`:
/// `arnNamespace: app-integrations`).
pub const ARN_NAMESPACE: &str = "app-integrations";

/// The page size a paginated `List` uses when the caller sends no `MaxResults`: the
/// largest page the model allows.
///
/// Every listing of this service binds the same `MaxResults` `range 1..50` and reports a
/// page under the same `@length 1..50`, so one number serves them all —
/// `ListApplications`, `ListApplicationAssociations`, `ListDataIntegrations`,
/// `ListDataIntegrationAssociations`, `ListEventIntegrations` and
/// `ListEventIntegrationAssociations` (`smithy_query(query="operation",
/// operation="ListApplications,ListApplicationAssociations,ListDataIntegrations,
/// ListDataIntegrationAssociations,ListEventIntegrations,ListEventIntegrationAssociations")`).
/// That census is the whole listing surface, since each of those six derives its page
/// size from here through [`page_size`]: a listing added or re-bound with another range
/// is what would make this number wrong, and all six are where to check it.
pub const DEFAULT_MAX_RESULTS: usize = 50;

/// The most event integrations this emulator stores at once.
///
/// AWS caps EventIntegrations with a service quota and reports an exceeded cap as
/// `ResourceQuotaExceededException` ("the allowed quota for the resource has been
/// exceeded"), which `CreateEventIntegration` models. The NUMBER here is this
/// emulator's own bound, not an AWS quota: it keeps an in-memory store that only a
/// caller's delete ever shrinks from growing without end, and sits far above anything a
/// test or a client script creates.
pub const MAX_STORED_EVENT_INTEGRATIONS: usize = 1_000;

/// The most applications this emulator stores at once.
///
/// AWS caps Applications with a service quota and reports an exceeded cap as
/// `ResourceQuotaExceededException` ("the allowed quota for the resource has been
/// exceeded"), which `CreateApplication` models. The NUMBER here is this emulator's own
/// bound, not an AWS quota: it keeps an in-memory store that only a caller's delete ever
/// shrinks from growing without end, and sits far above anything a test or a client
/// script creates.
pub const MAX_STORED_APPLICATIONS: usize = 1_000;

/// The most data integrations this emulator stores at once.
///
/// AWS caps DataIntegrations with a service quota and reports an exceeded cap as
/// `ResourceQuotaExceededException` ("the allowed quota for the resource has been
/// exceeded"), which `CreateDataIntegration` models. The NUMBER here is this emulator's
/// own bound, not an AWS quota: it keeps an in-memory store that only a caller's delete
/// ever shrinks from growing without end, and sits far above anything a test or a
/// client script creates.
pub const MAX_STORED_DATA_INTEGRATIONS: usize = 1_000;

/// The most data integration associations this emulator stores at once.
///
/// AWS caps DataIntegrationAssociations with a service quota and reports an exceeded cap
/// as `ResourceQuotaExceededException`, which `CreateDataIntegrationAssociation` models.
/// The NUMBER here is this emulator's own bound, for the same reason as
/// [`MAX_STORED_DATA_INTEGRATIONS`]: an in-memory store a caller must not be able to
/// grow without end.
pub const MAX_STORED_DATA_INTEGRATION_ASSOCIATIONS: usize = 1_000;

/// The most `ClientToken` -> data integration entries this emulator remembers at once.
///
/// The create writes one per stored integration and the delete drops the one that
/// minted the integration it removes, so this index can never hold more entries than
/// there are stored integrations: the ceiling is stated as the same number so the two
/// cannot drift apart. [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::remember_client_token`]
/// enforces it without refusing anything — it first drops entries whose integration is
/// gone, and past the ceiling simply does not remember the token (a forgotten token
/// makes a replay create a fresh resource, which the integration ceiling already
/// bounds).
pub const MAX_REMEMBERED_CLIENT_TOKENS: usize = MAX_STORED_DATA_INTEGRATIONS;

/// The most `ClientToken` -> event integration entries this emulator remembers at
/// once, the [`MAX_REMEMBERED_CLIENT_TOKENS`] of the event-integration index and
/// enforced the same way, by
/// [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::remember_event_client_token`].
pub const MAX_REMEMBERED_EVENT_CLIENT_TOKENS: usize = MAX_STORED_EVENT_INTEGRATIONS;

/// The most `ClientToken` -> application entries this emulator remembers at once, the
/// [`MAX_REMEMBERED_CLIENT_TOKENS`] of the application index and enforced the same way,
/// by [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::remember_application_client_token`].
pub const MAX_REMEMBERED_APPLICATION_CLIENT_TOKENS: usize = MAX_STORED_APPLICATIONS;

/// The most `ClientToken` -> data integration association entries this emulator
/// remembers at once, the [`MAX_REMEMBERED_CLIENT_TOKENS`] of the association index and
/// enforced the same way, by
/// [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::remember_association_client_token`].
pub const MAX_REMEMBERED_ASSOCIATION_CLIENT_TOKENS: usize =
    MAX_STORED_DATA_INTEGRATION_ASSOCIATIONS;

/// Remember, in `index` and under the ceiling `ceiling`, that the create carrying
/// `token` minted the resource `minted`.
///
/// The ONE implementation of the bound every `ClientToken` index of this service is
/// written through, so the indexes cannot drift apart: each key is caller-supplied, so
/// no index may grow one request at a time. It refuses nothing — at the ceiling the
/// entries whose minted resource is no longer stored are dropped first (they can only
/// resolve to nothing), and if that frees no room the token is simply not remembered
/// rather than the create refused, since a forgotten token makes a replay create a fresh
/// resource, which the store's own ceiling already bounds.
///
/// `is_stored` answers whether a remembered resource is still held by the store this
/// index points into. It is a function rather than the store itself so that this one
/// body serves stores holding records of different types.
fn remember_minted_resource(
    index: &mut BTreeMap<String, String>,
    ceiling: usize,
    is_stored: &dyn Fn(&str) -> bool,
    token: String,
    minted: String,
) {
    if index.len() >= ceiling {
        index.retain(|_, remembered| is_stored(remembered));
    }
    if index.len() < ceiling {
        index.insert(token, minted);
    }
}

/// What a create answers a request carrying a `ClientToken` with: the resource the token
/// already minted, nothing (the token minted nothing, so the create may proceed), or the
/// refusal sentence for a token that minted ANOTHER resource than this request addresses.
///
/// The ONE implementation of the READ half of this service's idempotency rule, the
/// counterpart of [`remember_minted_resource`] — which every `ClientToken` index is
/// written through — and of [`client_token_minted_other_resource`] — which words every
/// such refusal: look the token up in this resource type's index, resolve it through the
/// store that index points into, and answer with the stored record only when it is the
/// resource this request addresses; otherwise refuse, because a token replayed against
/// another resource asks for one the earlier call never created. Every `Create*` of this
/// service resolves its replay through this body, so they cannot come to disagree about
/// the scope of a replay, and a create added later cannot forget the scope check.
///
/// `addresses` answers whether a stored record is the one this request addresses. The
/// identity differs per resource — an application's (`Namespace`, `Name`) pair, an
/// integration's `Name`, an association's parent integration — so it is a parameter,
/// together with the index and the store, rather than a comparison written out here;
/// that also lets this one body serve stores holding records of different types.
///
/// `resource_type` and `addressed_by` are what the refusal names: the type of resource
/// the token minted something else of, and every member this request identifies its
/// resource by with the value the caller sent. The handler reports the returned sentence
/// as the invalid-request error its own model declares.
pub(crate) fn minted_resource_replay<'a, R>(
    index: &BTreeMap<String, String>,
    store: &'a BTreeMap<String, R>,
    client_token: Option<&str>,
    addresses: &dyn Fn(&R) -> bool,
    resource_type: &str,
    addressed_by: &[(&str, &str)],
) -> Result<Option<&'a R>, String> {
    match client_token
        .and_then(|token| index.get(token))
        .and_then(|minted| store.get(minted))
    {
        Some(record) if addresses(record) => Ok(Some(record)),
        Some(_) => Err(client_token_minted_other_resource(
            resource_type,
            addressed_by,
        )),
        None => Ok(None),
    }
}

/// The resource type name AppIntegrations calls an event integration in the text of a
/// `ResourceNotFoundException` — the Smithy shape name of the resource
/// (`smithy_query(query="operation", operation="GetEventIntegration")`: the resource is
/// addressed by its `Name`).
pub const EVENT_INTEGRATION_RESOURCE: &str = "EventIntegration";

/// The same, for a data integration, which is addressed by an opaque identifier rather
/// than by a name (`GetDataIntegration`'s `Identifier` label).
pub const DATA_INTEGRATION_RESOURCE: &str = "DataIntegration";

/// The same, for an application, which is addressed by an `ArnOrUUID` identifier
/// (`GetApplication`'s `Arn` label).
pub const APPLICATION_RESOURCE: &str = "Application";

/// The same, for a data integration association, addressed by an opaque identifier
/// (`UpdateDataIntegrationAssociation`'s `DataIntegrationAssociationIdentifier` label).
pub const DATA_INTEGRATION_ASSOCIATION_RESOURCE: &str = "DataIntegrationAssociation";

/// What a resource addressed by its `Name` member is called in a not-found message.
pub const ADDRESSED_BY_NAME: &str = "name";

/// What a resource addressed by an opaque `Identifier` is called in one.
pub const ADDRESSED_BY_IDENTIFIER: &str = "identifier";

/// The `Name` member a create identifies the resource it is making by, named as the
/// model spells it — which is how a refusal about the REQUEST (rather than about a
/// resource the account holds) points at the member the caller sent, see
/// [`client_token_minted_other_resource`].
pub const NAME_MEMBER: &str = "Name";

/// The `Namespace` member that, together with [`NAME_MEMBER`], identifies an
/// application.
pub const NAMESPACE_MEMBER: &str = "Namespace";

/// The `DataIntegrationIdentifier` member a create of a data integration association
/// identifies the integration its association belongs to by, named as the model spells
/// it (`smithy_query(query="operation",
/// operation="CreateDataIntegrationAssociation")`: the request carries
/// `DataIntegrationIdentifier` on its URI label) — the member a refusal about the
/// REQUEST points at, see [`client_token_minted_other_resource`].
pub const DATA_INTEGRATION_IDENTIFIER_MEMBER: &str = "DataIntegrationIdentifier";

/// What the PARENT identifier of a data integration association is called in the
/// two-part not-found message of that association (see
/// [`data_integration_association_not_found`]).
pub const ADDRESSED_BY_DATA_INTEGRATION_NAME: &str = "DataIntegrationName";

/// What the association's OWN identifier is called in the same message.
pub const ADDRESSED_BY_DATA_INTEGRATION_ASSOCIATION_ID: &str = "DataIntegrationAssociationId";

/// AppIntegrations' wording for a resource the request named and this account does not
/// hold: the resource TYPE, how the request addressed it, and the value it sent —
/// `"Could not find EventIntegration with name: demo."`,
/// `"Could not find DataIntegration with identifier: <id>."`.
///
/// Request-derived and one template for every resource of this service, so each handler
/// words its 404 through this function rather than inventing a sentence of its own: a
/// client or operator that reads the not-found text sees one shape across the API.
pub fn not_found_message(resource_type: &str, addressed_by: &str, value: &str) -> String {
    format!("Could not find {resource_type} with {addressed_by}: {value}.")
}

/// [`not_found_message`] for the event integration `name` the request named.
pub fn event_integration_not_found(name: &str) -> String {
    not_found_message(EVENT_INTEGRATION_RESOURCE, ADDRESSED_BY_NAME, name)
}

/// AppIntegrations' wording for a `DeleteEventIntegration` of an integration a client still
/// holds an association of: "if the event integration is associated with clients, the request
/// is rejected" (that operation's own documentation).
///
/// The sentence names what failed and why, with the integration's own name — the only variable
/// part — taken from the request; the resource type is spelled as this API's own shapes spell
/// it ([`EVENT_INTEGRATION_RESOURCE`] and the `EventIntegrationAssociation` shape
/// `ListEventIntegrationAssociations` reports).
pub fn event_integration_still_associated(name: &str) -> String {
    format!(
        "Failed to delete {EVENT_INTEGRATION_RESOURCE} with {ADDRESSED_BY_NAME}: {name}. An \
         {EVENT_INTEGRATION_RESOURCE} with {EVENT_INTEGRATION_RESOURCE}Associations cannot be \
         deleted."
    )
}

/// [`not_found_message`] for the data integration `identifier` the request named.
pub fn data_integration_not_found(identifier: &str) -> String {
    not_found_message(DATA_INTEGRATION_RESOURCE, ADDRESSED_BY_IDENTIFIER, identifier)
}

/// [`not_found_message`] for the application `identifier` the request named.
pub fn application_not_found(identifier: &str) -> String {
    not_found_message(APPLICATION_RESOURCE, ADDRESSED_BY_IDENTIFIER, identifier)
}

/// AppIntegrations' wording for a `DeleteApplication` of an application a client still holds an
/// association of: "if the application has associations, you must delete them first" (that
/// operation's own documentation).
///
/// ONE template with [`event_integration_still_associated`], because it is one rule — a resource
/// of this service that clients still hold associations of is not deletable — and AWS words both
/// alike: what failed, the resource type and the resource's own NAME taken from state, then the
/// association type that holds it. The resource types are spelled as this API's own shapes spell
/// them ([`APPLICATION_RESOURCE`] and the `ApplicationAssociationSummary` shape
/// `ListApplicationAssociations` reports).
pub fn application_still_associated(name: &str) -> String {
    format!(
        "Failed to delete {APPLICATION_RESOURCE} with {ADDRESSED_BY_NAME}: {name}. An \
         {APPLICATION_RESOURCE} with {APPLICATION_RESOURCE}Associations cannot be deleted."
    )
}

/// AppIntegrations' wording for a resource the request addressed by a PAIR of
/// identifiers and this account does not hold: the resource TYPE, then each identifier
/// named by the member it arrived on together with the value the request sent.
///
/// A resource a request addresses by naming both its parent and itself is reported with
/// BOTH values, because either of the two can be the one that resolved to nothing and
/// the single-identifier template ([`not_found_message`]) would drop the other from the
/// diagnostic.
pub fn not_found_message_for_pair(
    resource_type: &str,
    first: (&str, &str),
    second: (&str, &str),
) -> String {
    let (first_label, first_value) = first;
    let (second_label, second_value) = second;
    format!(
        "Could not find {resource_type} with {first_label}: {first_value} and \
         {second_label}: {second_value}."
    )
}

/// [`not_found_message_for_pair`] for the data integration association a request
/// addressed by the two identifiers its path carries: the parent data integration and
/// the association within it.
///
/// The association is the resource such a call addresses, so this one sentence reports
/// it whichever of the two identifiers resolved to nothing — a parent that names no
/// stored integration is not reported as a missing integration, because the request
/// asked about the association.
pub fn data_integration_association_not_found(
    data_integration_identifier: &str,
    data_integration_association_identifier: &str,
) -> String {
    not_found_message_for_pair(
        DATA_INTEGRATION_ASSOCIATION_RESOURCE,
        (
            ADDRESSED_BY_DATA_INTEGRATION_NAME,
            data_integration_identifier,
        ),
        (
            ADDRESSED_BY_DATA_INTEGRATION_ASSOCIATION_ID,
            data_integration_association_identifier,
        ),
    )
}

/// The sentence a create gives a `ClientToken` that is NOT a retry of the request
/// carrying it: the resource TYPE the token already minted something else of, then every
/// member this request identifies its resource by, each with the value the request sent.
///
/// An `@idempotencyToken` makes a create repeatable, so a second call carrying the token
/// of a resource this service already minted is answered with that resource. That holds
/// only for a RETRY — a call addressing the SAME resource. A token replayed against
/// another resource asks for one the earlier call never created, so it is refused with
/// the invalid-request error every create of this service models, rather than answered
/// with a resource the caller did not name. One template, so all of them word it alike.
pub fn client_token_minted_other_resource(
    resource_type: &str,
    addressed_by: &[(&str, &str)],
) -> String {
    let addressed = addressed_by
        .iter()
        .map(|(label, value)| format!("{label}: {value}"))
        .collect::<Vec<_>>()
        .join(" and ");
    format!(
        "The ClientToken of this request already created another {resource_type} than the \
         one with {addressed}."
    )
}

/// How AppIntegrations refuses a request that would leave two applications sharing one
/// (`Namespace`, `Name`) pair — the pair an application's identity is.
///
/// The sentence is entirely FIXED: it names neither the application nor the namespace,
/// so nothing from the request is interpolated into it. One breach of this one
/// uniqueness invariant has ONE answer, whichever operation breaks it: the create that
/// would mint a second holder of the pair and the update that would rename an
/// application onto a pair another one holds answer the SAME status, error and
/// sentence — the `InvalidRequestException` (HTTP 400, "the request is not valid") both
/// of them model. A name already in use is a property of the request that no retry
/// changes, unlike the resource-state conflict the update's `ConflictException`
/// reports ("verify the application's current state and retry the request").
///
/// The PREDICATE that decides the breach is shared with the sentence:
/// [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::application_pair_taken`]
/// is the one place that says which pairs collide, so the create and the rename cannot
/// come to disagree about which pairs may coexist.
pub const APPLICATION_NAME_ALREADY_IN_USE: &str =
    "Application name is invalid. Name already in use.";

/// The same, for the name a DataIntegration is identified by within the account: one
/// sentence for the breach, shared by the create that would take the name twice and the
/// update that would rename a data integration onto a name another one holds.
///
/// Here the name IS the identity the caller addresses the resource by, so the sentence
/// carries it; the error each operation reports it as is the one its own model declares
/// (`CreateDataIntegration` declares the duplicate-resource error, `UpdateDataIntegration`
/// does not and reports the invalid-request one).
///
/// The PREDICATE that decides the breach is shared with the sentence:
/// [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::data_integration_name_taken`]
/// is the one place that says which names collide, so the create and the rename cannot
/// come to disagree about which names may coexist.
pub fn data_integration_name_already_exists(name: &str) -> String {
    format!("A data integration named {name} already exists.")
}

/// The persisted tags as the modelled `TagMap`.
///
/// An untagged resource reports an EMPTY map, never an absent member: "this resource
/// has no tags" is an answer the service owns, and a client that reads an absent member
/// cannot tell it from "the tag set was not reported". The model constrains `TagMap` to
/// 1..200 entries, yet the recorded AWS responses in corpus `simparity-wire-aws-v1`
/// carry `"Tags": {}` for an untagged application and for an untagged data integration,
/// so the wire is the authority for the empty case and every read path of this service
/// reports it the same way.
pub fn modeled_tags(tags: &BTreeMap<String, String>) -> HashMap<String, String> {
    tags.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// The most tags one resource of this service carries at once: the maximum the modelled
/// `TagMap` admits (`smithy_query(query="operation", operation="TagResource")`: `tags`
/// is a `TagMap` of `len 1..200`, and the same shape is what every read reports back),
/// so a tag set this service stores is one it can also report.
pub const MAX_TAGS_PER_RESOURCE: usize = 200;

/// The ARN resource-type segment of an application, the part before the `/` in
/// `arn:aws:app-integrations:<region>:<account>:application/<id>`.
pub const APPLICATION_ARN_SEGMENT: &str = "application";

/// The ARN resource-type segment of an event integration.
pub const EVENT_INTEGRATION_ARN_SEGMENT: &str = "event-integration";

/// The ARN resource-type segment of a data integration.
pub const DATA_INTEGRATION_ARN_SEGMENT: &str = "data-integration";

/// The ARN resource-type segment of a data integration association.
pub const DATA_INTEGRATION_ASSOCIATION_ARN_SEGMENT: &str = "data-integration-association";

/// The ARN resource-type segment of an application association.
pub const APPLICATION_ARN_ASSOCIATION_SEGMENT: &str = "application-association";

/// The ARN resource-type segment of an event integration association.
pub const EVENT_INTEGRATION_ASSOCIATION_ARN_SEGMENT: &str = "event-integration-association";

/// The sentence the TAGGING operations give a `ResourceArn` this account holds no
/// taggable resource under: fixed text, then the ARN the request sent, verbatim.
///
/// Deliberately NOT the resource-scoped [`not_found_message`] family the
/// `Get`/`Update`/`Delete` paths word their 404s through. Those address ONE resource
/// type by that type's own identifier, so they can name it; a tagging operation is
/// handed an arbitrary ARN instead (`smithy_query(query="operation",
/// operation="TagResource,UntagResource,ListTagsForResource")`: `resourceArn` targets
/// the plain `Arn` shape, bound to no resource) and resolves no resource type before
/// refusing — so its refusal names none either, whatever type the ARN itself claims,
/// and a caller is told about exactly the value it sent.
pub fn tagged_resource_not_found(arn: &str) -> String {
    format!("Could not find resource with Arn: {arn}.")
}

/// The `ApplicationType` of an application whose create named none, which is a value
/// the SERVICE assigns rather than one the caller supplies: `STANDARD` for an ordinary
/// application, and `SERVICE` for one the deprecated `IsService` flag marks as a
/// service — the model deprecates `IsService` "in favor of ApplicationType", so the two
/// members name one fact about the application. Both are values of the modelled enum
/// (`smithy_query(query="shape", shape="ApplicationType")`: STANDARD | SERVICE |
/// MCP_SERVER | A2A_SERVER).
pub fn assigned_application_type(is_service: bool) -> &'static str {
    if is_service {
        APPLICATION_TYPE_SERVICE
    } else {
        APPLICATION_TYPE_STANDARD
    }
}

/// The two `ApplicationType` values this service assigns on its own (see
/// [`assigned_application_type`]); the other two are only ever a caller's choice.
pub const APPLICATION_TYPE_STANDARD: &str = "STANDARD";
pub const APPLICATION_TYPE_SERVICE: &str = "SERVICE";

/// Whether this `ApplicationType` is one [`assigned_application_type`] derives from the
/// service flag, rather than one only a caller can have named: `STANDARD` and `SERVICE`
/// are the two the service assigns itself, so they are the service's to keep in step
/// with the flag, while `MCP_SERVER` and `A2A_SERVER` are never derived from it and stay
/// as stored until a request names a type itself.
pub fn is_assigned_application_type(application_type: &str) -> bool {
    application_type == APPLICATION_TYPE_STANDARD || application_type == APPLICATION_TYPE_SERVICE
}

/// The `ApplicationType` an application carries once an update's members are applied.
///
/// `IsService` and `ApplicationType` name ONE fact about an application — the model
/// deprecates the flag "in favor of ApplicationType" — and the type is the half this
/// SERVICE derives from it ([`assigned_application_type`]), so a write that MOVES the
/// flag and names no type of its own re-derives the type from the new flag instead of
/// leaving the two halves pointing opposite ways. A type the request names is stored as
/// sent, exactly as the create prefers a named type over the derived one; a flag that is
/// re-sent unchanged derives nothing, and neither does one sent to an application whose
/// stored type is one only a caller can have named
/// ([`is_assigned_application_type`]), because that type was never derived from the flag.
pub fn updated_application_type<'a>(
    requested_type: Option<&'a str>,
    requested_is_service: Option<bool>,
    stored_is_service: bool,
    stored_type: &'a str,
) -> &'a str {
    if let Some(requested_type) = requested_type {
        return requested_type;
    }
    match requested_is_service {
        Some(is_service)
            if is_service != stored_is_service && is_assigned_application_type(stored_type) =>
        {
            assigned_application_type(is_service)
        }
        _ => stored_type,
    }
}

/// The `IntegrationType` this service assigns an integration that `CreateDataIntegration`
/// minted: that operation creates an integration which PULLS data from an external
/// source into the service ("the URI of the data source", "the configuration for what
/// files should be pulled from the source"), and such an integration is classified as an
/// import. It is a constant of that class, not a per-run value: the recorded AWS
/// `GetDataIntegration` responses in corpus `simparity-wire-aws-v1` report it for the
/// integrations the corpus creates.
pub const INTEGRATION_TYPE_IMPORT: &str = "IMPORT";

/// Whether two values of a modelled shape this service stores carry the same data.
///
/// The modules under [`crate::ops::types`] are rendered from the service's Smithy model
/// and derive `Debug`, `Clone` and `Default` only, so a stored configuration shape
/// cannot be compared with `==`. An update has to tell a member that actually CHANGED
/// from one re-sent exactly as it is already stored — that is what decides whether the
/// resource's own clock moves — so the comparison lives here, member by member, and is
/// written once for every handler instead of once per operation file.
///
/// Two values are the same when every member is: a member this service keeps as a plain
/// `String`, number or boolean compares with `==`, a nested shape compares through this
/// trait, and an absent member equals only an absent one.
pub trait SameValue {
    /// Whether `self` and `other` carry the same data.
    fn same_value(&self, other: &Self) -> bool;
}

impl<T: SameValue> SameValue for Option<T> {
    fn same_value(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(left), Some(right)) => left.same_value(right),
            (None, None) => true,
            _ => false,
        }
    }
}

/// A list is the same as another when it holds the same entries in the same ORDER: the
/// model's lists are sequences, so a reordering is a change.
impl<T: SameValue> SameValue for Vec<T> {
    fn same_value(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .zip(other.iter())
                .all(|(left, right)| left.same_value(right))
    }
}

impl SameValue for ApplicationSourceConfig {
    fn same_value(&self, other: &Self) -> bool {
        self.external_url_config
            .same_value(&other.external_url_config)
    }
}

impl SameValue for ExternalUrlConfig {
    fn same_value(&self, other: &Self) -> bool {
        self.access_url == other.access_url && self.approved_origins == other.approved_origins
    }
}

impl SameValue for Subscription {
    fn same_value(&self, other: &Self) -> bool {
        self.event == other.event && self.description == other.description
    }
}

impl SameValue for Publication {
    fn same_value(&self, other: &Self) -> bool {
        self.event == other.event
            && self.schema == other.schema
            && self.description == other.description
    }
}

impl SameValue for ApplicationConfig {
    fn same_value(&self, other: &Self) -> bool {
        self.contact_handling.same_value(&other.contact_handling)
    }
}

impl SameValue for ContactHandling {
    fn same_value(&self, other: &Self) -> bool {
        self.scope == other.scope
    }
}

impl SameValue for IframeConfig {
    fn same_value(&self, other: &Self) -> bool {
        self.allow == other.allow && self.sandbox == other.sandbox
    }
}

impl SameValue for AuthConfig {
    fn same_value(&self, other: &Self) -> bool {
        self.auth_type == other.auth_type
            && self.credential_provider_identifier == other.credential_provider_identifier
            && self.audience_override == other.audience_override
    }
}

impl SameValue for ExecutionConfiguration {
    fn same_value(&self, other: &Self) -> bool {
        self.execution_mode == other.execution_mode
            && self
                .on_demand_configuration
                .same_value(&other.on_demand_configuration)
            && self
                .schedule_configuration
                .same_value(&other.schedule_configuration)
    }
}

impl SameValue for OnDemandConfiguration {
    fn same_value(&self, other: &Self) -> bool {
        self.start_time == other.start_time && self.end_time == other.end_time
    }
}

impl SameValue for ScheduleConfiguration {
    fn same_value(&self, other: &Self) -> bool {
        self.first_execution_from == other.first_execution_from
            && self.object == other.object
            && self.schedule_expression == other.schedule_expression
    }
}

/// The persisted `EventFilter` of an event integration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventFilterRecord {
    pub source: String,
}

/// One stored event integration: everything `CreateEventIntegration` was given
/// plus the ARN the service minted for it, so `Get`/`List` report the identical
/// values `Create` returned instead of recomputing or echoing them.
#[derive(Debug, Clone)]
pub struct EventIntegrationRecord {
    pub name: String,
    pub arn: String,
    pub description: Option<String>,
    pub event_bridge_bus: String,
    pub event_filter: EventFilterRecord,
    pub tags: BTreeMap<String, String>,
    pub client_token: Option<String>,
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
}

impl EventIntegrationRecord {
    /// The persisted event filter as the modelled shape.
    pub fn modeled_event_filter(&self) -> EventFilter {
        EventFilter {
            source: self.event_filter.source.clone(),
        }
    }

    /// This record's tags as the modelled `TagMap` (see [`modeled_tags`]).
    pub fn modeled_tags(&self) -> HashMap<String, String> {
        modeled_tags(&self.tags)
    }

    /// This record as a `ListEventIntegrations` summary.
    pub fn to_event_integration(&self) -> EventIntegration {
        EventIntegration {
            event_integration_arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            description: self.description.clone(),
            event_filter: Some(self.modeled_event_filter()),
            event_bridge_bus: Some(self.event_bridge_bus.clone()),
            tags: Some(self.modeled_tags()),
        }
    }
}

/// One stored application: every member `CreateApplication` was given plus the id
/// and ARN the service minted for it, so `GetApplication` reports the identical
/// values instead of echoing a request or recomputing them.
///
/// The nested configuration members are kept as the modelled shapes they arrive
/// as — they are plain data this service only stores and reports, so a parallel
/// record type for each would add conversions without adding meaning.
#[derive(Debug, Clone)]
pub struct ApplicationRecord {
    /// The `UUID` this service minted for the application: its identity, and the
    /// last segment of [`ApplicationRecord::arn`].
    pub id: String,
    pub arn: String,
    pub name: String,
    pub namespace: String,
    pub description: Option<String>,
    pub application_source_config: ApplicationSourceConfig,
    /// The members below that are NOT optional are the ones this service fills in for
    /// an application whose create named none of them, so a read reports the stored
    /// default rather than nothing at all: the three collections start EMPTY, the
    /// iframe configuration starts as the empty structure, and the application type
    /// starts as the one [`assigned_application_type`] assigns. An update replaces each
    /// of them whole, exactly as it replaces a value a create did supply.
    pub subscriptions: Vec<Subscription>,
    pub publications: Vec<Publication>,
    pub permissions: Vec<String>,
    pub tags: BTreeMap<String, String>,
    pub is_service: bool,
    pub initialization_timeout: Option<i32>,
    pub application_config: Option<ApplicationConfig>,
    pub iframe_config: IframeConfig,
    pub application_type: String,
    pub auth_config: Option<AuthConfig>,
    pub client_token: Option<String>,
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
    /// The region the call that last changed this application was made in — the create's
    /// own region until an update actually changes a member, and that update's region
    /// afterwards (model: `GetApplicationResponse.LastModifiedRegion` and
    /// `ApplicationSummary.LastModifiedRegion`, "The Amazon Web Services Region where
    /// the application was last modified"). It moves with
    /// [`ApplicationRecord::last_modified_time`] and stays put whenever that does.
    pub last_modified_region: String,
}

impl ApplicationRecord {
    /// This record's tags as the modelled `TagMap` (see [`modeled_tags`]).
    pub fn modeled_tags(&self) -> HashMap<String, String> {
        modeled_tags(&self.tags)
    }

    /// This record as a `ListApplications` summary — every member of that shape read off the
    /// stored application, so a listing cannot report a value a read of the same application
    /// does not.
    pub fn to_application_summary(&self) -> ApplicationSummary {
        ApplicationSummary {
            arn: Some(self.arn.clone()),
            id: Some(self.id.clone()),
            name: Some(self.name.clone()),
            namespace: Some(self.namespace.clone()),
            created_time: Some(::aws_smithy_types::DateTime::from(self.created_time)),
            last_modified_time: Some(::aws_smithy_types::DateTime::from(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
            is_service: self.is_service,
            application_type: Some(self.application_type.clone()),
        }
    }
}

/// One stored data integration: everything `CreateDataIntegration` was given, plus the
/// id and ARN the service minted for it, so `Get`/`List` report the identical values
/// `Create` returned instead of recomputing or echoing them.
#[derive(Debug, Clone)]
pub struct DataIntegrationRecord {
    pub id: String,
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    pub kms_key: String,
    /// How this service classifies the integration — a value it assigns, not one the
    /// create carries (see [`INTEGRATION_TYPE_IMPORT`]). No `Create`/`Get`/`List`
    /// output of the shipped model declares a member for it
    /// (`smithy_query(query="operation", operation="GetDataIntegration")`), yet the API
    /// reports it on the READ: `GetDataIntegration` answers it from this field (see
    /// [`crate::ops::types::GetDataIntegrationAnswer`]), so what the read reports is
    /// whatever the record stores.
    pub integration_type: String,
    pub source_uri: Option<String>,
    pub schedule_configuration: Option<ScheduleConfiguration>,
    pub file_configuration: Option<FileConfiguration>,
    pub object_configuration: Option<HashMap<String, HashMap<String, Vec<String>>>>,
    pub tags: BTreeMap<String, String>,
    pub client_token: Option<String>,
    /// When this record was created, and when it was last changed. No `Create`/`Get`/
    /// `List` output models a timestamp, so neither is reported today; they are
    /// persisted because `UpdateDataIntegration` (a scaffold stub) is what moves the
    /// second one, and a resource's own times are part of the record rather than of
    /// one operation's response.
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
}

impl DataIntegrationRecord {
    /// This record's tags as the modelled `TagMap` (see [`modeled_tags`]).
    pub fn modeled_tags(&self) -> HashMap<String, String> {
        modeled_tags(&self.tags)
    }

    /// This record as a `ListDataIntegrations` summary — the three members that
    /// shape carries (`smithy_query(query="shape", shape="DataIntegrationSummary")`:
    /// `Arn`, `Name`, `SourceURI`).
    pub fn to_summary(&self) -> DataIntegrationSummary {
        DataIntegrationSummary {
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            source_uri: self.source_uri.clone(),
        }
    }
}

/// One stored data integration association: the client the data integration was
/// associated for, where it writes to, and how its execution is configured, plus the id
/// and ARN the service minted — so `ListDataIntegrationAssociations` reports what
/// `CreateDataIntegrationAssociation` persisted rather than echoing a request.
#[derive(Debug, Clone)]
pub struct DataIntegrationAssociationRecord {
    /// The `UUID` this service minted for the association: its identity, and the last
    /// segment of [`DataIntegrationAssociationRecord::arn`].
    pub id: String,
    pub arn: String,
    /// The id of the data integration this association belongs to, which is how the
    /// associations of one integration are found (see
    /// [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::associations_of`]).
    pub data_integration_id: String,
    pub data_integration_arn: String,
    pub client_id: Option<String>,
    pub destination_uri: Option<String>,
    pub object_configuration: Option<HashMap<String, HashMap<String, Vec<String>>>>,
    pub client_association_metadata: Option<HashMap<String, String>>,
    pub execution_configuration: Option<ExecutionConfiguration>,
    pub client_token: Option<String>,
    /// When this record was created, and when its `ExecutionConfiguration` was last
    /// changed by `UpdateDataIntegrationAssociation`. No output of this service models a
    /// timestamp, so neither is reported; they are part of the record rather than of one
    /// operation's response.
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
}

impl DataIntegrationAssociationRecord {
    /// This record as a `ListDataIntegrationAssociations` summary — the members that
    /// shape carries (`smithy_query(query="shape",
    /// shape="DataIntegrationAssociationSummary")`).
    ///
    /// `LastExecutionStatus` is "the execution status of the last job": this emulator
    /// runs no import/export job, so no job has ever run for this association and the
    /// member is absent rather than carrying a status for work nothing performed.
    pub fn to_summary(&self) -> DataIntegrationAssociationSummary {
        DataIntegrationAssociationSummary {
            data_integration_association_arn: Some(self.arn.clone()),
            data_integration_arn: Some(self.data_integration_arn.clone()),
            client_id: self.client_id.clone(),
            destination_uri: self.destination_uri.clone(),
            last_execution_status: None,
            execution_configuration: self.execution_configuration.clone(),
        }
    }
}

/// One stored application association: the client an application is associated with,
/// the application it belongs to, and the ARN this service minted for the association —
/// so `ListApplicationAssociations` reports persisted records rather than a fixed answer.
///
/// Nothing in THIS API creates one: AppIntegrations publishes no create for an
/// application association (`smithy_query(query="digest")` binds a create for every
/// other resource of this service and none for this one). The association comes into
/// being on the side of the client that associates the application, which is why the
/// record's `client_id` is that client's identifier rather than anything this service
/// mints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationAssociationRecord {
    /// The identity of the association, and the last segment of
    /// [`ApplicationAssociationRecord::arn`].
    pub id: String,
    pub arn: String,
    /// The id of the application this association belongs to, which is how the
    /// associations of one application are found (see
    /// [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::application_associations_of`]).
    pub application_id: String,
    pub application_arn: String,
    pub client_id: String,
}

impl ApplicationAssociationRecord {
    /// This record as a `ListApplicationAssociations` summary — the three members that
    /// shape carries (`smithy_query(query="shape",
    /// shape="ApplicationAssociationSummary")`: `ApplicationAssociationArn`,
    /// `ApplicationArn`, `ClientId`).
    pub fn to_summary(&self) -> ApplicationAssociationSummary {
        ApplicationAssociationSummary {
            application_association_arn: Some(self.arn.clone()),
            application_arn: Some(self.application_arn.clone()),
            client_id: Some(self.client_id.clone()),
        }
    }
}

/// One stored event integration association: the client an event integration is
/// associated with, the EventBridge rule that client's association runs on, and the id
/// and ARN this service minted for the association — so
/// `ListEventIntegrationAssociations` reports persisted records rather than a fixed
/// answer.
///
/// Nothing in THIS API creates one: AppIntegrations publishes no create for an event
/// integration association (`smithy_query(query="digest")` binds a create for every
/// other resource of this service and none for this one). The association comes into
/// being on the side of the client that associates the event integration, which is why
/// the record's `client_id` is that client's own identifier rather than anything this
/// service mints — it is written through the seam such a client reaches
/// ([`client_event_associations`]), which is also where the EventBridge rule the
/// association runs on is put in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventIntegrationAssociationRecord {
    /// The identity of the association, and the last segment of
    /// [`EventIntegrationAssociationRecord::arn`].
    pub id: String,
    pub arn: String,
    /// The name of the event integration this association belongs to, which is how the
    /// associations of one integration are found (see
    /// [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::event_integration_associations_of`]).
    pub event_integration_name: String,
    pub client_id: Option<String>,
    pub event_bridge_rule_name: Option<String>,
    pub client_association_metadata: BTreeMap<String, String>,
}

impl EventIntegrationAssociationRecord {
    /// This record as the `EventIntegrationAssociation` a listing reports — the members
    /// that shape carries (`smithy_query(query="shape",
    /// shape="EventIntegrationAssociation")`: `EventIntegrationAssociationArn`,
    /// `EventIntegrationAssociationId`, `EventIntegrationName`, `ClientId`,
    /// `EventBridgeRuleName`, `ClientAssociationMetadata`).
    ///
    /// `ClientAssociationMetadata` is reported only when the association carries any:
    /// the metadata belongs to the client that made the association, so an association
    /// stored without it has no map to report rather than an empty one.
    pub fn to_association(&self) -> EventIntegrationAssociation {
        EventIntegrationAssociation {
            event_integration_association_arn: Some(self.arn.clone()),
            event_integration_association_id: Some(self.id.clone()),
            event_integration_name: Some(self.event_integration_name.clone()),
            client_id: self.client_id.clone(),
            event_bridge_rule_name: self.event_bridge_rule_name.clone(),
            client_association_metadata: (!self.client_association_metadata.is_empty()).then(
                || {
                    self.client_association_metadata
                        .iter()
                        .map(|(key, value)| (key.clone(), value.clone()))
                        .collect()
                },
            ),
        }
    }
}

/// Why `config` is not a valid `ExecutionConfiguration`, or `None` when it is.
///
/// ONE rule, shared by the create and the update of an association so the two cannot
/// disagree: `ExecutionMode` ("the mode for data import/export execution") selects which
/// nested configuration the association runs on, so exactly the block belonging to the
/// named mode has to be there — `ON_DEMAND` runs on an `OnDemandConfiguration`,
/// `SCHEDULED` on a `ScheduleConfiguration` — and the block belonging to the other mode
/// is never part of a configuration this service could act on. On top of that the TIMES
/// the named block carries have to name instants: an `OnDemandConfiguration`'s
/// `StartTime` and `EndTime` are documented as "an Unix/epoch string in milliseconds", so
/// a value that is not one names no instant, and a window whose end precedes its start
/// names no window; a `ScheduleConfiguration`'s `FirstExecutionFrom` is judged by the same
/// rule against the forms ITS documentation names ([`schedule_configuration_problem`]), so
/// the two halves of one configuration are judged alike rather than one of them going
/// unread.
///
/// The returned sentence is built from the request (the member and the constraint it
/// broke), which is what the caller needs to fix it; the operations report it as the
/// `InvalidRequestException` ("the request is not valid") they model.
pub fn execution_configuration_problem(config: &ExecutionConfiguration) -> Option<String> {
    let on_demand_present = config.on_demand_configuration.is_some();
    let scheduled_present = config.schedule_configuration.is_some();
    let (expected, unexpected, required_block, other_block) = match config.execution_mode.as_str() {
        EXECUTION_MODE_ON_DEMAND => (
            on_demand_present,
            scheduled_present,
            "OnDemandConfiguration",
            "ScheduleConfiguration",
        ),
        EXECUTION_MODE_SCHEDULED => (
            scheduled_present,
            on_demand_present,
            "ScheduleConfiguration",
            "OnDemandConfiguration",
        ),
        // The boundary refuses a value outside the `ExecutionMode` enum before a handler
        // runs, so every mode reaching here is one of the two above.
        other => return Some(format!("ExecutionMode {other} is not supported.")),
    };
    if !expected {
        return Some(format!(
            "ExecutionConfiguration with ExecutionMode {} requires {required_block}.",
            config.execution_mode
        ));
    }
    if unexpected {
        return Some(format!(
            "ExecutionConfiguration with ExecutionMode {} does not accept {other_block}.",
            config.execution_mode
        ));
    }
    if let Some(schedule) = config.schedule_configuration.as_ref() {
        return schedule_configuration_problem(SCHEDULE_CONFIGURATION_MEMBER, schedule);
    }
    let on_demand = config.on_demand_configuration.as_ref()?;
    let start = epoch_millis(&on_demand.start_time).ok_or_else(|| {
        format!(
            "OnDemandConfiguration.StartTime must be a Unix/epoch time in milliseconds, got {}.",
            on_demand.start_time
        )
    });
    let start = match start {
        Ok(start) => start,
        Err(problem) => return Some(problem),
    };
    let end = on_demand.end_time.as_deref()?;
    match epoch_millis(end) {
        None => Some(format!(
            "OnDemandConfiguration.EndTime must be a Unix/epoch time in milliseconds, got {end}."
        )),
        Some(end_millis) if end_millis < start => Some(format!(
            "OnDemandConfiguration.EndTime {end} must not precede StartTime {}.",
            on_demand.start_time
        )),
        Some(_) => None,
    }
}

/// The member an `ExecutionConfiguration` carries its schedule under, which is the name
/// the refusal of a value inside it reports — `ExecutionConfiguration.ScheduleConfiguration`
/// on both association write paths (`smithy_query(query="shape",
/// shape="ExecutionConfiguration")`).
const SCHEDULE_CONFIGURATION_MEMBER: &str = "ScheduleConfiguration";

/// The member `CreateDataIntegration` carries the SAME `ScheduleConfiguration` shape under
/// (`smithy_query(query="operation", operation="CreateDataIntegration")`: `ScheduleConfig`),
/// so the refusal of a value inside it names the member that request actually sent.
pub const SCHEDULE_CONFIG_MEMBER: &str = "ScheduleConfig";

/// Why `config` is not a `ScheduleConfiguration` this service could act on, or `None`
/// when it is. `member` is the request member the block arrived under, so the refusal
/// names what the caller has to fix wherever this shape is sent.
///
/// ONE rule for every request that carries a schedule, for the same reason the execution
/// configuration has one: `FirstExecutionFrom` is documented as "the start date for
/// objects to import in the first flow run as an Unix/epoch timestamp in milliseconds or
/// in ISO-8601 format" (`smithy_query(query="shape", shape="ScheduleConfiguration")`), so
/// a value in NEITHER of those forms names no instant and no schedule can start from it —
/// exactly what an `OnDemandConfiguration` time that is no epoch time means. A value in
/// either documented form is accepted ([`names_an_instant`]); the member is optional, so a
/// schedule that sends none has no start date to judge.
///
/// The returned sentence is built from the request (the member and the value it carried),
/// which is what the caller needs to fix it; the operations report it as the
/// `InvalidRequestException` ("the request is not valid") they model.
pub fn schedule_configuration_problem(
    member: &str,
    config: &ScheduleConfiguration,
) -> Option<String> {
    let first_execution_from = config.first_execution_from.as_deref()?;
    (!names_an_instant(first_execution_from)).then(|| {
        format!(
            "{member}.FirstExecutionFrom must be a Unix/epoch time in milliseconds or an \
             ISO-8601 timestamp, got {first_execution_from}."
        )
    })
}

/// Whether `value` names an instant in one of the two forms a `FirstExecutionFrom` is
/// documented to take: an Unix/epoch timestamp in milliseconds, or ISO-8601.
///
/// The epoch form is read exactly as the sibling on-demand times are ([`epoch_millis`]),
/// so one configuration's two halves read a time the same way. The ISO-8601 form is read
/// through the tree's one reading of a date-time string
/// ([`service_common::date_time_json::date_time_of`]) — which resolves the `Z` form and
/// the numeric UTC offset alike — with the two parts ISO-8601 lets a written instant leave
/// implicit supplied first: a calendar DATE with no time of day is that date's own
/// midnight, which is what a member documented as a start DATE asks for, and a date-time
/// with no zone is read as UTC. Text outside both forms names no instant.
fn names_an_instant(value: &str) -> bool {
    if epoch_millis(value).is_some() {
        return true;
    }
    let dated: ::std::borrow::Cow<'_, str> = if value.contains('T') {
        ::std::borrow::Cow::Borrowed(value)
    } else {
        ::std::borrow::Cow::Owned(format!("{value}T00:00:00"))
    };
    let zoned: ::std::borrow::Cow<'_, str> =
        if ::service_common::rfc3339::split_utc_offset(&dated).is_some() {
            dated
        } else {
            ::std::borrow::Cow::Owned(format!("{dated}Z"))
        };
    ::service_common::date_time_json::date_time_of(&zoned).is_some()
}

/// The class a failed validation of a data integration association is reported under in
/// the message of the refused create.
const ASSOCIATION_VALIDATION_FAILURE_CLASS: &str = "DATA_INTEGRATION_ASSOCIATION_VALIDATION_EXCEPTION";

/// Whether `source_uri` names something BENEATH an Amazon S3 bucket rather than the bucket
/// itself.
///
/// An S3 data source IS the bucket: the parts of it an integration pulls from are the
/// `FileConfiguration`'s own `Folders`, documented as "identifiers for the source folders
/// to pull all files from recursively" (`smithy_query(query="shape",
/// shape="FileConfiguration")`), so a prefix beneath the bucket is configured there rather
/// than spelled into the URI.
///
/// What the URI NAMES is the tree's one reading of an `s3://` location
/// ([`service_common::s3_uri::bucket_and_prefix`]), so the bucket and the path under it are
/// resolved here exactly as every other service resolves them: the scheme's case, an
/// authority that is no bucket name and a key's own characters are that reading's business
/// rather than this rule's. A URI naming the bucket root — with or without the bare
/// separator — is the bucket itself, and one under any other scheme is no S3 source at all.
fn s3_source_uri_names_a_prefix(source_uri: &str) -> bool {
    ::service_common::s3_uri::bucket_and_prefix(source_uri)
        .is_some_and(|(_bucket, prefix)| !prefix.is_empty())
}

/// How AppIntegrations refuses a `CreateDataIntegration` whose data source it will not
/// create an integration for, or `None` for a source it accepts.
///
/// The one source rule this service applies ([`s3_source_uri_names_a_prefix`]), worded as
/// the refusal reports it: the failure is reported AS A FAILURE OF THAT CREATE, naming the
/// integration the request asked for, the rule the source broke and the source itself. The
/// variable parts are the request's own `Name` and `SourceURI`; everything else is fixed.
///
/// The operation reports it as the `InvalidRequestException` ("the request is not valid")
/// it models, and nothing is written: an unusable source means no DataIntegration, so the
/// name the call asked for is still free.
pub fn data_integration_source_problem(name: &str, source_uri: &str) -> Option<String> {
    s3_source_uri_names_a_prefix(source_uri).then(|| {
        format!(
            "Failed to create DataIntegration with name: {name}. Source S3 only supports \
             bucket name. SourceURI: {source_uri} includes a bucket prefix."
        )
    })
}

/// The reason that wrapped validation failure carries. Fixed text: the service reports
/// the validation that declined the association, which is about reaching the data source
/// of its integration and so names no member of the request, and it reports the same
/// reason for every association it declines. It is reached ONLY for a request this
/// service declines ([`execution_configuration_problem`]); an association this service
/// can act on is still created.
const ASSOCIATION_SOURCE_ACCESS_DENIED: &str = "Access Denied to S3 Bucket";

/// How AppIntegrations refuses a `CreateDataIntegrationAssociation` it will not create
/// the association for: the failure is reported AS A FAILURE OF THAT CREATE, naming the
/// data integration the association would belong to, and the validation that declined it
/// is wrapped into the sentence under the class that raised it.
///
/// The only part taken from the request is the data integration it names, resolved to the
/// id this service minted for it; everything else is fixed, because the service reports
/// the validation that declined the association rather than a complaint about a single
/// request member (the member-level detail [`execution_configuration_problem`] computes
/// goes to the operator's log instead). The model states no cross-member rule for an
/// `ExecutionConfiguration`, so this refusal's wording is recorded behaviour.
pub fn data_integration_association_not_created(data_integration_id: &str) -> String {
    format!(
        "Failed to create DataIntegrationAssociation for DataIntegration \
         {data_integration_id}. {ASSOCIATION_VALIDATION_FAILURE_CLASS}: \
         {ASSOCIATION_SOURCE_ACCESS_DENIED}"
    )
}

/// The two values `ExecutionMode` accepts, from the model's enum
/// (`smithy_query(query="shape", shape="ExecutionMode")`).
pub const EXECUTION_MODE_ON_DEMAND: &str = "ON_DEMAND";
pub const EXECUTION_MODE_SCHEDULED: &str = "SCHEDULED";

/// The two values `AuthType` accepts, from the model's enum
/// (`smithy_query(query="shape", shape="AuthType")`).
pub const AUTH_TYPE_API_KEY: &str = "API_KEY";
pub const AUTH_TYPE_CONNECT_JWT: &str = "CONNECT_JWT";

/// The `ApplicationType` a caller names itself when the application must authenticate
/// to an external endpoint, beside the two [`assigned_application_type`] assigns — from
/// the modelled enum (`smithy_query(query="shape", shape="ApplicationType")`: STANDARD |
/// SERVICE | MCP_SERVER | A2A_SERVER).
pub const APPLICATION_TYPE_A2A_SERVER: &str = "A2A_SERVER";

/// Whether an application of this type can only exist with an authentication type.
///
/// `AuthType`'s own documentation keys that requirement to the application's TYPE —
/// "you must specify an authentication type for `A2A_SERVER` applications"
/// (`smithy_query(query="doc", shape="AuthConfig", member="AuthType")`) — and names
/// exactly one of the four modelled types, so the other three may be stored with no
/// authentication setting at all.
pub fn requires_auth_type(application_type: &str) -> bool {
    application_type == APPLICATION_TYPE_A2A_SERVER
}

/// How this service refuses an application whose type demands an authentication type its
/// authentication setting does not name.
///
/// AWS words this one ENTIRELY in fixed text, interpolating nothing from the request or from
/// state: the requirement is keyed to the one application type that carries it
/// ([`requires_auth_type`], from `AuthType`'s own documentation — "you must specify an
/// authentication type for `A2A_SERVER` applications"), so the sentence names that type in
/// prose rather than quoting a member or a value back.
pub const AUTH_CONFIG_REQUIRED: &str = "AuthConfig is required for A2A server applications.";

/// Why an application that would be STORED with this `ApplicationType` and this
/// `AuthConfig` is not one this service can hold, or `None` when it is.
///
/// Both sentences of the `AuthConfig` member documentation apply to the RESOURCE, not
/// to one request: the type-keyed one ([`requires_auth_type`]), which is about the
/// application's type and so cannot be judged from an authentication setting alone, and
/// the member-combination one ([`auth_config_problem`]). Every write path that persists
/// an application judges the pair it would leave behind through this one helper — the
/// create from the type and setting it is about to store, the update from the type and
/// setting the application carries once the request's members are applied — so no
/// sequence of calls can leave a stored application the documentation says cannot exist.
pub fn application_auth_problem(
    application_type: &str,
    config: Option<&AuthConfig>,
) -> Option<String> {
    if requires_auth_type(application_type)
        && config
            .and_then(|config| config.auth_type.as_deref())
            .is_none()
    {
        return Some(AUTH_CONFIG_REQUIRED.to_string());
    }
    config.and_then(auth_config_problem)
}

/// The host an `AudienceOverride` may not name, from the member's own documentation
/// (`smithy_query(query="doc", shape="AuthConfig", member="AudienceOverride")`): the
/// audience of a token this service issues is the application's, never the service's own.
const RESERVED_AUDIENCE_SUBSTRING: &str = "connect.amazonaws.com";

/// Why `config` is not a valid `AuthConfig`, or `None` when it is.
///
/// ONE rule, shared by the create and the update of an application so the two cannot
/// disagree: `AuthType` ("the type of authentication that Connect Customer uses to call
/// the external application endpoint") selects which of the other members an
/// authentication setting may carry, so a member the named type does not take is never
/// part of a configuration this service could act on — a `CredentialProviderIdentifier`
/// is what `API_KEY` authenticates WITH ("you must specify this ARN when `AuthType` is
/// `API_KEY`. Don't specify it when `AuthType` is `CONNECT_JWT`") and an
/// `AudienceOverride` is a claim only the token `CONNECT_JWT` issues carries ("you can
/// specify this parameter only when `AuthType` is `CONNECT_JWT`"). On top of that an
/// `AudienceOverride` names the audience of that token, so it may not name this service
/// itself ("the value can't contain `connect.amazonaws.com`").
///
/// A configuration that names no `AuthType` at all is legal HERE: the model makes the
/// member optional and the two rules keyed to a type then name none — except
/// `AudienceOverride`, which is allowed ONLY alongside `CONNECT_JWT` and so has no type
/// to travel with. Whether the application it belongs to may be stored without an
/// authentication type is the one sentence of the same member-doc block that is keyed to
/// the APPLICATION's type instead, which [`application_auth_problem`] judges.
///
/// The returned sentence is built from the request (the member and the constraint it
/// broke), which is what the caller needs to fix it; the operations report it as the
/// `InvalidRequestException` ("the request is not valid") they model.
pub fn auth_config_problem(config: &AuthConfig) -> Option<String> {
    let auth_type = config.auth_type.as_deref();
    let credential = config.credential_provider_identifier.is_some();
    match auth_type {
        Some(AUTH_TYPE_CONNECT_JWT) if credential => {
            return Some(
                "AuthConfig.CredentialProviderIdentifier must not be specified when AuthType is \
                 CONNECT_JWT."
                    .to_string(),
            );
        }
        Some(AUTH_TYPE_API_KEY) if !credential => {
            return Some(
                "AuthConfig.CredentialProviderIdentifier must be specified when AuthType is \
                 API_KEY."
                    .to_string(),
            );
        }
        _ => {}
    }
    let audience = config.audience_override.as_deref()?;
    if auth_type != Some(AUTH_TYPE_CONNECT_JWT) {
        return Some(
            "AuthConfig.AudienceOverride can be specified only when AuthType is CONNECT_JWT."
                .to_string(),
        );
    }
    audience.contains(RESERVED_AUDIENCE_SUBSTRING).then(|| {
        format!("AuthConfig.AudienceOverride must not contain {RESERVED_AUDIENCE_SUBSTRING}.")
    })
}

/// `value` read as the "Unix/epoch string in milliseconds" an `OnDemandConfiguration`
/// time is documented to be, which is also one of the two forms a
/// `ScheduleConfiguration`'s `FirstExecutionFrom` takes ([`names_an_instant`]), or `None`
/// when it is neither.
fn epoch_millis(value: &str) -> Option<u64> {
    value.parse::<u64>().ok()
}

/// Per-service state for com-amazonaws-appintegrations-amazonappintegrationservice. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsAppintegrationsAmazonappintegrationserviceState {
    /// Every stored application, keyed by the `UUID` this service minted for it —
    /// the resource's identity in this API, and what both identifier forms resolve
    /// to (see [`Self::application_id`]). A `BTreeMap` so list order, and therefore
    /// pagination, is deterministic. Bounded at [`MAX_STORED_APPLICATIONS`] entries
    /// by the create that writes it ([`Self::has_room_for_another_application`]), so
    /// a caller cannot grow it without end.
    pub applications: BTreeMap<String, ApplicationRecord>,
    /// `ClientToken` -> application id, so a retried `CreateApplication` carrying
    /// the token of a completed one answers with the id and ARN it already minted
    /// instead of creating a second application or failing as a duplicate. A
    /// separate map from [`Self::idempotency`] and [`Self::data_integration_idempotency`]
    /// because one token namespace belongs to one resource type. Bounded at
    /// [`MAX_REMEMBERED_APPLICATION_CLIENT_TOKENS`] by
    /// [`Self::remember_application_client_token`].
    pub application_idempotency: BTreeMap<String, String>,
    /// Every stored event integration, keyed by its name — the resource's
    /// identity in this API. A `BTreeMap` so list order, and therefore
    /// pagination, is deterministic. Bounded at [`MAX_STORED_EVENT_INTEGRATIONS`]
    /// entries by the create that writes it
    /// ([`Self::has_room_for_another_event_integration`]), so a caller cannot grow it
    /// without end.
    pub event_integrations: BTreeMap<String, EventIntegrationRecord>,
    /// `ClientToken` -> integration name, so a retried `CreateEventIntegration`
    /// carrying the token of a completed one answers with the ARN it already
    /// minted instead of creating a second resource or failing as a duplicate. One
    /// entry per stored integration, which the delete drops with it, so the ceiling
    /// above bounds this too.
    pub idempotency: BTreeMap<String, String>,
    /// Every stored data integration, keyed by the id the service minted for it —
    /// this resource's identity, which `Get`/`Delete` address it by. A `BTreeMap`
    /// for the same reason as above, and bounded at [`MAX_STORED_DATA_INTEGRATIONS`]
    /// entries by the create that writes it ([`Self::has_room_for_another_data_integration`]),
    /// so a caller cannot grow it without end.
    pub data_integrations: BTreeMap<String, DataIntegrationRecord>,
    /// `ClientToken` -> data integration id, the `data_integrations` counterpart of
    /// [`Self::idempotency`]. A separate map because the two tokens address
    /// different resources: one token namespace per resource, so a token used on a
    /// `CreateEventIntegration` cannot resolve to a data integration. Bounded at
    /// [`MAX_REMEMBERED_CLIENT_TOKENS`] by [`Self::remember_client_token`].
    pub data_integration_idempotency: BTreeMap<String, String>,
    /// Every stored data integration association, keyed by the id the service minted for
    /// it — this resource's identity, which `UpdateDataIntegrationAssociation` addresses
    /// it by. One map for every integration's associations rather than one per
    /// integration, so an association is stored exactly once and
    /// [`Self::associations_of`] is the one way to find the ones a given integration has.
    /// A `BTreeMap` so list order, and therefore pagination, is deterministic, and
    /// bounded at [`MAX_STORED_DATA_INTEGRATION_ASSOCIATIONS`] entries by the create that
    /// writes it ([`Self::has_room_for_another_data_integration_association`]).
    /// `DeleteDataIntegration` reads it: AWS deletes only a DataIntegration that has no
    /// DataIntegrationAssociations.
    pub data_integration_associations: BTreeMap<String, DataIntegrationAssociationRecord>,
    /// `ClientToken` -> data integration association id, the association counterpart of
    /// [`Self::data_integration_idempotency`] and a separate map for the same reason:
    /// one token namespace per resource type. Bounded at
    /// [`MAX_REMEMBERED_ASSOCIATION_CLIENT_TOKENS`] by
    /// [`Self::remember_association_client_token`].
    pub data_integration_association_idempotency: BTreeMap<String, String>,
    /// Every stored application association, keyed by its id. One map for every
    /// application's associations rather than one per application, so an association is
    /// stored exactly once and [`Self::application_associations_of`] is the one way to
    /// find the ones a given application has. A `BTreeMap` so list order, and therefore
    /// pagination, is deterministic.
    ///
    /// Nothing in this API CREATES one — see [`ApplicationAssociationRecord`] — so no
    /// request path grows it: an application this service created has no associations
    /// until the client side associates it, and `ListApplicationAssociations` reports
    /// whatever is stored here. What a client's associate writes it through is
    /// [`client_application_associations::associate_application`], which bounds it at
    /// [`client_application_associations::MAX_STORED_APPLICATION_ASSOCIATIONS`] entries so
    /// that path cannot grow it without end, and a client's disassociate takes exactly its
    /// own record back out again.
    ///
    /// The one request path that writes it is a `DeleteApplication` that applies: it drops
    /// the associations of the application it removes
    /// ([`Self::remove_application_associations_of`]), since an association exists only as
    /// part of the application it belongs to. That write only ever SHRINKS the map, so
    /// this field needs no stored-resource ceiling of its own beyond the one the
    /// associating seam declares.
    pub application_associations: BTreeMap<String, ApplicationAssociationRecord>,
    /// Every stored event integration association, keyed by its id. One map for every
    /// event integration's associations rather than one per integration, so an
    /// association is stored exactly once and [`Self::event_integration_associations_of`]
    /// is the one way to find the ones a given integration has. A `BTreeMap` so list
    /// order, and therefore pagination, is deterministic.
    ///
    /// No operation of this API writes it — see [`EventIntegrationAssociationRecord`]: an
    /// event integration this service created has no associations until the client side
    /// associates it, and `ListEventIntegrationAssociations` reports whatever is stored
    /// here. What a client's associate writes it through is
    /// [`client_event_associations::associate_event_integration`], which bounds it at
    /// [`client_event_associations::MAX_STORED_EVENT_INTEGRATION_ASSOCIATIONS`] entries
    /// so that path cannot grow it without end either. No request path writes it at all:
    /// unlike `DeleteApplication`, `DeleteEventIntegration` REFUSES a delete while the
    /// integration is still associated rather than dropping its association records, so
    /// nothing is removed from here along a request either.
    pub event_integration_associations: BTreeMap<String, EventIntegrationAssociationRecord>,
    /// The secret the six listings of this service authenticate their page cursors under,
    /// drawn from the system's randomness when the store is created ([`PageTokenKey`]):
    /// it is what lets [`decode_cursor`] tell a `NextToken` one of those listings ISSUED
    /// from a value a caller assembled, since the position a token names travels inside
    /// the token and there is no page kept on the side to look up.
    pub page_token_key: PageTokenKey,
}

impl ComAmazonawsAppintegrationsAmazonappintegrationserviceState {
    /// The id of the application `identifier` names, or `None` when this account holds
    /// none.
    ///
    /// The application operations address the resource by `ArnOrUUID` (model:
    /// `GetApplication.Arn`, pattern `^(arn:aws:…|[a-f0-9]{8}-…)(:[\w\$]+)?$`), so both
    /// forms this service hands out resolve: the `Id` it minted and the `Arn` built
    /// from that id, either of them optionally carrying the trailing `:<qualifier>` the
    /// pattern allows. Nothing else does — an ARN is matched against the stored one in
    /// full, exactly as [`Self::data_integration_id`] matches a data integration's, so
    /// a foreign ARN ending in the same id (another account, Region, vendor or resource
    /// type) names no application here.
    pub fn application_id(&self, identifier: &str) -> Option<String> {
        if let Some(id) = self.exact_application_id(identifier) {
            return Some(id);
        }
        let (base, _qualifier) = identifier.rsplit_once(':')?;
        self.exact_application_id(base)
    }

    /// [`Self::application_id`] for an identifier carrying no qualifier: the minted id
    /// itself, or the whole ARN built from it.
    fn exact_application_id(&self, identifier: &str) -> Option<String> {
        if self.applications.contains_key(identifier) {
            return Some(identifier.to_string());
        }
        self.applications
            .values()
            .find(|record| record.arn == identifier)
            .map(|record| record.id.clone())
    }

    /// Whether another application already holds the (`namespace`, `name`) pair — the
    /// pair an application's identity is — and so whether taking it would breach that
    /// uniqueness invariant.
    ///
    /// The ONE place this service decides what makes two application identities collide,
    /// shared by both operations that can breach it, so neither can come to admit a pair
    /// the other refuses: `CreateApplication` asks with `except_id` `None`, since a create
    /// competes with every stored application, and `UpdateApplication` asks with the id of
    /// the application being renamed, which holds its own pair and so must not count as a
    /// collision with itself. The sentence both answer the breach with is
    /// [`APPLICATION_NAME_ALREADY_IN_USE`]; the modelled error each reports it as stays
    /// with the call site, since the two operations model different error sets.
    pub fn application_pair_taken(
        &self,
        namespace: &str,
        name: &str,
        except_id: Option<&str>,
    ) -> bool {
        self.applications.values().any(|record| {
            record.namespace == namespace
                && record.name == name
                && Some(record.id.as_str()) != except_id
        })
    }

    /// Whether the store can hold another application, which is what
    /// `CreateApplication` checks BEFORE it mints one: past
    /// [`MAX_STORED_APPLICATIONS`] it refuses with the quota error that operation
    /// models, for the same reason as [`Self::has_room_for_another_data_integration`].
    pub fn has_room_for_another_application(&self) -> bool {
        self.applications.len() < MAX_STORED_APPLICATIONS
    }

    /// Remember that the create carrying `token` minted the application `id`, so a
    /// retry under that token answers with the resource it already made.
    ///
    /// Bounded exactly as [`Self::remember_client_token`] is, and for the same reason:
    /// the key is caller-supplied, so the index it is written into cannot be allowed to
    /// grow one request at a time. Both go through [`remember_minted_resource`], which
    /// is that one bound.
    pub fn remember_application_client_token(&mut self, token: String, id: String) {
        let Self {
            applications,
            application_idempotency,
            ..
        } = self;
        remember_minted_resource(
            application_idempotency,
            MAX_REMEMBERED_APPLICATION_CLIENT_TOKENS,
            &|minted| applications.contains_key(minted),
            token,
            id,
        );
    }

    /// The id of the data integration `identifier` names, or `None` when this account
    /// holds none.
    ///
    /// `Identifier` is documented as "a unique identifier for the DataIntegration"
    /// (`smithy_query(query="doc", shape="GetDataIntegrationRequest",
    /// member="Identifier")`) and is constrained only to a non-blank string, so both
    /// forms the service hands out address the resource: the `Id` it minted and the
    /// `Arn` built from that id. Nothing else resolves — not a name, because two
    /// resources could not then be told apart from one, and not an ARN this service
    /// did not mint, which is matched against the stored one in full so that a
    /// foreign ARN ending in the same id (another account, Region, vendor or resource
    /// type) names no resource here.
    pub fn data_integration_id(&self, identifier: &str) -> Option<String> {
        if self.data_integrations.contains_key(identifier) {
            return Some(identifier.to_string());
        }
        self.data_integrations
            .values()
            .find(|record| record.arn == identifier)
            .map(|record| record.id.clone())
    }

    /// Whether another data integration already holds `name` — the name a DataIntegration
    /// is identified by within the account — and so whether taking it would breach that
    /// uniqueness invariant.
    ///
    /// The ONE place this service decides what makes two data-integration names collide,
    /// shared by both operations that can breach it, exactly as
    /// [`Self::application_pair_taken`] is: `CreateDataIntegration` asks with `except_id`
    /// `None`, and `UpdateDataIntegration` asks with the id of the integration being
    /// renamed, which already holds its own name. The sentence both answer the breach with
    /// is [`data_integration_name_already_exists`]; the modelled error each reports it as
    /// stays with the call site, since the create models the duplicate-resource error and
    /// the update does not.
    pub fn data_integration_name_taken(&self, name: &str, except_id: Option<&str>) -> bool {
        self.data_integrations
            .values()
            .any(|record| record.name == name && Some(record.id.as_str()) != except_id)
    }

    /// Whether the store can hold another event integration, which is what
    /// `CreateEventIntegration` checks BEFORE it mints one: past
    /// [`MAX_STORED_EVENT_INTEGRATIONS`] it refuses with the quota error that operation
    /// models, for the same reason as [`Self::has_room_for_another_data_integration`].
    pub fn has_room_for_another_event_integration(&self) -> bool {
        self.event_integrations.len() < MAX_STORED_EVENT_INTEGRATIONS
    }

    /// Whether the store can hold another data integration, which is what
    /// `CreateDataIntegration` checks BEFORE it mints one: past
    /// [`MAX_STORED_DATA_INTEGRATIONS`] it refuses with the quota error the operation
    /// models, so this in-memory store cannot be grown without end one request at a
    /// time. A caller's delete frees a slot again.
    pub fn has_room_for_another_data_integration(&self) -> bool {
        self.data_integrations.len() < MAX_STORED_DATA_INTEGRATIONS
    }

    /// Whether the store can hold another data integration association, which is what
    /// `CreateDataIntegrationAssociation` checks BEFORE it mints one: past
    /// [`MAX_STORED_DATA_INTEGRATION_ASSOCIATIONS`] it refuses with the quota error that
    /// operation models, for the same reason as
    /// [`Self::has_room_for_another_data_integration`].
    pub fn has_room_for_another_data_integration_association(&self) -> bool {
        self.data_integration_associations.len() < MAX_STORED_DATA_INTEGRATION_ASSOCIATIONS
    }

    /// The associations the data integration `integration_id` has, in the deterministic
    /// order of the ids this service minted for them.
    pub fn associations_of<'a>(
        &'a self,
        integration_id: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a DataIntegrationAssociationRecord)> {
        self.data_integration_associations
            .iter()
            .filter(move |(_, record)| record.data_integration_id == integration_id)
    }

    /// The associations the application `application_id` has, in the deterministic order
    /// of the association ids.
    pub fn application_associations_of<'a>(
        &'a self,
        application_id: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a ApplicationAssociationRecord)> {
        self.application_associations
            .iter()
            .filter(move |(_, record)| record.application_id == application_id)
    }

    /// The associations the event integration `name` has, in the deterministic order of
    /// the association ids.
    ///
    /// The integration is named, not resolved: an event integration is addressed by its
    /// name throughout this API, so the associations of one are exactly the stored ones
    /// carrying that name.
    pub fn event_integration_associations_of<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = (&'a String, &'a EventIntegrationAssociationRecord)> {
        self.event_integration_associations
            .iter()
            .filter(move |(_, record)| record.event_integration_name == name)
    }

    /// Whether the application `application_id` is associated with any client, which is
    /// what `DeleteApplication` refuses an unforced delete on.
    pub fn has_application_associations(&self, application_id: &str) -> bool {
        self.application_associations_of(application_id).next().is_some()
    }

    /// Drop every association of the application `application_id` and answer how many were
    /// dropped: what a `DeleteApplication` that REMOVES the application does with them,
    /// since an association exists only as part of the application it belongs to.
    ///
    /// Reached on every applied delete, not only on one carrying `Force`: a delete the
    /// request does not force is refused while the application still holds an association
    /// ([`Self::has_application_associations`]), so an unforced delete that gets this far
    /// has none and this drops nothing. The one write any request makes to
    /// [`Self::application_associations`], and one that only shrinks it.
    pub fn remove_application_associations_of(&mut self, application_id: &str) -> usize {
        let before = self.application_associations.len();
        self.application_associations
            .retain(|_, record| record.application_id != application_id);
        before - self.application_associations.len()
    }

    /// Whether the event integration `name` is associated with any client, which is what
    /// `DeleteEventIntegration` refuses a delete on, for the same reason as
    /// [`Self::has_data_integration_associations`]: a resource something still depends on
    /// is not deletable.
    pub fn has_event_integration_associations(&self, name: &str) -> bool {
        self.event_integration_associations_of(name).next().is_some()
    }

    /// Whether the data integration `integration_id` has ever been associated, which is
    /// what `CreateDataIntegrationAssociation` refuses a second association on and
    /// `DeleteDataIntegration` refuses a delete on.
    pub fn has_data_integration_associations(&self, integration_id: &str) -> bool {
        self.associations_of(integration_id).next().is_some()
    }

    /// The id of the association `identifier` names WITHIN the data integration
    /// `integration_id`, or `None` when that integration has none.
    ///
    /// Both forms this service hands out resolve — the minted `Id` and the `Arn` built
    /// from it — and both are matched only against the associations of this integration,
    /// so an association of another integration is not reachable through it.
    pub fn data_integration_association_id(
        &self,
        integration_id: &str,
        identifier: &str,
    ) -> Option<String> {
        self.associations_of(integration_id)
            .find(|(id, record)| id.as_str() == identifier || record.arn == identifier)
            .map(|(id, _)| id.clone())
    }

    /// Remember that the create carrying `token` minted the association `id`, so a retry
    /// under that token answers with the association it already made.
    ///
    /// Bounded exactly as [`Self::remember_client_token`] is, and for the same reason:
    /// the key is caller-supplied, so the index it is written into cannot be allowed to
    /// grow one request at a time. Both go through [`remember_minted_resource`], which
    /// is that one bound.
    pub fn remember_association_client_token(&mut self, token: String, id: String) {
        let Self {
            data_integration_associations,
            data_integration_association_idempotency,
            ..
        } = self;
        remember_minted_resource(
            data_integration_association_idempotency,
            MAX_REMEMBERED_ASSOCIATION_CLIENT_TOKENS,
            &|minted| data_integration_associations.contains_key(minted),
            token,
            id,
        );
    }

    /// Remember that the create carrying `token` minted the data integration `id`, so a
    /// retry under that token answers with the resource it already made.
    ///
    /// Bounded by [`remember_minted_resource`], and it refuses nothing: entries whose
    /// integration is no longer stored are dropped first (they can only resolve to
    /// nothing), and past [`MAX_REMEMBERED_CLIENT_TOKENS`] the token is simply not
    /// remembered — a forgotten token makes a replay create a fresh resource, which
    /// [`Self::has_room_for_another_data_integration`] already bounds.
    pub fn remember_client_token(&mut self, token: String, id: String) {
        let Self {
            data_integrations,
            data_integration_idempotency,
            ..
        } = self;
        remember_minted_resource(
            data_integration_idempotency,
            MAX_REMEMBERED_CLIENT_TOKENS,
            &|minted| data_integrations.contains_key(minted),
            token,
            id,
        );
    }

    /// Remember that the create carrying `token` minted the event integration `name`,
    /// so a retry under that token answers with the resource it already made.
    ///
    /// Bounded exactly as [`Self::remember_client_token`] is, and for the same reason:
    /// the key is caller-supplied (`ClientToken`, `len 1..2048` — the length the
    /// boundary already enforces), so the index it is written into cannot be allowed to
    /// grow one request at a time. Entries whose integration is no longer stored are
    /// dropped first, and past [`MAX_REMEMBERED_EVENT_CLIENT_TOKENS`] the token is
    /// simply not remembered rather than the create refused — all of it the one bound
    /// [`remember_minted_resource`] holds.
    pub fn remember_event_client_token(&mut self, token: String, name: String) {
        let Self {
            event_integrations,
            idempotency,
            ..
        } = self;
        remember_minted_resource(
            idempotency,
            MAX_REMEMBERED_EVENT_CLIENT_TOKENS,
            &|minted| event_integrations.contains_key(minted),
            token,
            name,
        );
    }

    /// Which stored record an arbitrary `resourceArn` addresses: the taggable store that
    /// holds it and its key in that store, or `None` when this account holds no taggable
    /// resource under that ARN.
    ///
    /// The ONE resolution both tag accessors derive from, so the tag read
    /// ([`Self::tags_of`]) and the tag writes ([`Self::write_tags_of`]) cannot address
    /// different records: a tagging request carries a bare `Arn` bound to no resource, so
    /// the taggable stores — the three resources whose create takes `Tags` — are walked in
    /// turn and the ARN is matched against the stored one in FULL, exactly as
    /// [`Self::data_integration_id`] matches a data integration's, so an ARN of another
    /// account, Region, vendor or resource type names no resource here. A fourth taggable
    /// record type, or any change to how an ARN is matched, is one edit here.
    fn taggable_record(&self, arn: &str) -> Option<(TaggableStore, String)> {
        let applications = self
            .applications
            .iter()
            .map(|(key, record)| (TaggableStore::Applications, key, record.arn.as_str()));
        let event_integrations = self
            .event_integrations
            .iter()
            .map(|(key, record)| (TaggableStore::EventIntegrations, key, record.arn.as_str()));
        let data_integrations = self
            .data_integrations
            .iter()
            .map(|(key, record)| (TaggableStore::DataIntegrations, key, record.arn.as_str()));
        applications
            .chain(event_integrations)
            .chain(data_integrations)
            .find(|(_, _, stored)| *stored == arn)
            .map(|(store, key, _)| (store, key.clone()))
    }

    /// The stored tag set of the resource `arn` names, or `None` when this account holds
    /// no taggable resource under that ARN.
    ///
    /// A tag set is part of the record of the resource it belongs to — an application,
    /// an event integration or a data integration — so the tagging operations and every
    /// `Get`/`List` that reports `Tags` read the one copy. Which record that is comes
    /// from [`Self::taggable_record`], the single resolution this and
    /// [`Self::write_tags_of`] share.
    pub fn tags_of(&self, arn: &str) -> Option<&BTreeMap<String, String>> {
        match self.taggable_record(arn)? {
            (TaggableStore::Applications, key) => {
                self.applications.get(&key).map(|record| &record.tags)
            }
            (TaggableStore::EventIntegrations, key) => {
                self.event_integrations.get(&key).map(|record| &record.tags)
            }
            (TaggableStore::DataIntegrations, key) => {
                self.data_integrations.get(&key).map(|record| &record.tags)
            }
        }
    }

    /// [`Self::tags_of`] for a caller that changes the set: `write` is handed the tag set
    /// `TagResource` merges into and `UntagResource` removes keys from, on the resource's
    /// own record, so a later read of that resource reports the change. `None` when this
    /// account holds no taggable resource under `arn`, and nothing is written.
    ///
    /// It resolves the ARN through the same [`Self::taggable_record`] the read does, so
    /// an ARN the tag writes accept is exactly one the tag read reports, and an ARN
    /// either refuses is refused by both.
    ///
    /// The tag set is a member of the resource's own record, so a write that CHANGES it
    /// changes the resource: the record's own clock moves to this call's instant, and — on
    /// a record that keeps one — the region it was last modified in becomes `region`, the
    /// region this call was made in. A write that leaves the set exactly as it was (a
    /// re-sent tag, a key the resource does not carry) changed nothing, so it leaves both
    /// alone, the one rule every update path of this service follows (see
    /// [`ApplicationRecord::last_modified_region`]). Whether the set moved is decided by
    /// comparing it with what was stored, a set bounded at [`MAX_TAGS_PER_RESOURCE`]
    /// entries.
    ///
    /// Answers whether the write changed the stored set, so a caller can report what it
    /// did without deciding that question a second time.
    pub fn write_tags_of(
        &mut self,
        arn: &str,
        region: &str,
        write: impl FnOnce(&mut BTreeMap<String, String>),
    ) -> Option<bool> {
        /// Apply `write` to `tags` and report whether the stored set came out different.
        fn apply(
            tags: &mut BTreeMap<String, String>,
            write: impl FnOnce(&mut BTreeMap<String, String>),
        ) -> bool {
            let before = tags.clone();
            write(tags);
            *tags != before
        }

        let now = SystemTime::now();
        match self.taggable_record(arn)? {
            (TaggableStore::Applications, key) => {
                let record = self.applications.get_mut(&key)?;
                let changed = apply(&mut record.tags, write);
                if changed {
                    record.last_modified_time = now;
                    record.last_modified_region = region.to_string();
                }
                Some(changed)
            }
            (TaggableStore::EventIntegrations, key) => {
                let record = self.event_integrations.get_mut(&key)?;
                let changed = apply(&mut record.tags, write);
                if changed {
                    record.last_modified_time = now;
                }
                Some(changed)
            }
            (TaggableStore::DataIntegrations, key) => {
                let record = self.data_integrations.get_mut(&key)?;
                let changed = apply(&mut record.tags, write);
                if changed {
                    record.last_modified_time = now;
                }
                Some(changed)
            }
        }
    }
}

/// One of the stores a taggable record lives in, as the taggable-ARN resolution reports
/// it — the store half of "which record this ARN addresses", so a caller that resolved an
/// ARN reaches the record itself without repeating the resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaggableStore {
    Applications,
    EventIntegrations,
    DataIntegrations,
}

/// The region of the request being served: the third field of its SigV4
/// credential scope, falling back to [`DEFAULT_REGION`] for a request that is
/// not signed.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The ARN of an application in `region`:
/// `arn:aws:app-integrations:<region>:<account>:application/<id>`.
pub fn application_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{APPLICATION_ARN_SEGMENT}/{id}"),
    )
}

/// The ARN of an event integration in `region`:
/// `arn:aws:app-integrations:<region>:<account>:event-integration/<name>`.
pub fn event_integration_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{EVENT_INTEGRATION_ARN_SEGMENT}/{name}"),
    )
}

/// The ARN of a data integration in `region`:
/// `arn:aws:app-integrations:<region>:<account>:data-integration/<id>`.
///
/// Built from the minted `Id`, not from the caller's `Name`: `Id` is what this
/// resource's identity is, and the ARN is the other form of it.
pub fn data_integration_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{DATA_INTEGRATION_ARN_SEGMENT}/{id}"),
    )
}

/// The ARN of a data integration association in `region`:
/// `arn:aws:app-integrations:<region>:<account>:data-integration-association/<integration-id>/<association-id>`.
///
/// Nested under the integration it belongs to, because an association exists only as
/// part of one (its operations address it by both identifiers), and built from the
/// minted ids rather than from anything the caller sent.
pub fn data_integration_association_arn(
    region: &str,
    integration_id: &str,
    association_id: &str,
) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{DATA_INTEGRATION_ASSOCIATION_ARN_SEGMENT}/{integration_id}/{association_id}"),
    )
}

/// The ARN of an application association in `region`:
/// `arn:aws:app-integrations:<region>:<account>:application-association/<application-id>/<association-id>`.
///
/// Nested under the application it belongs to, for the same reason as
/// [`data_integration_association_arn`]: an association exists only as part of one
/// resource, and the ARN is built from stored ids rather than from anything a caller
/// sent.
pub fn application_association_arn(
    region: &str,
    application_id: &str,
    association_id: &str,
) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{APPLICATION_ARN_ASSOCIATION_SEGMENT}/{application_id}/{association_id}"),
    )
}

/// The ARN of an event integration association in `region`:
/// `arn:aws:app-integrations:<region>:<account>:event-integration-association/<event-integration-name>/<association-id>`.
///
/// Nested under the event integration it belongs to, for the same reason as
/// [`data_integration_association_arn`]: an association exists only as part of one
/// resource, and an event integration is addressed by its name.
pub fn event_integration_association_arn(
    region: &str,
    event_integration_name: &str,
    association_id: &str,
) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!(
            "{EVENT_INTEGRATION_ASSOCIATION_ARN_SEGMENT}/{event_integration_name}/{association_id}"
        ),
    )
}

/// What separates the fields a cursor's scope and a cursor's payload are built out of:
/// a control byte no name, id, ARN or application type of this API carries, so two
/// different scopes cannot be spelled the same way.
const CURSOR_FIELD_SEPARATOR: char = '\u{1f}';

/// The SEQUENCE a page cursor names a position in: the listing that walked it, and the
/// one thing that narrows that walk — the parent resource an association listing reports
/// under, the filter a listing was called with — or an empty field for a listing that has
/// none.
///
/// A cursor is a position in one sequence and in no other, so the token carries the
/// sequence's identity and [`decode_cursor`] refuses a token minted for another: a
/// position in a sibling collection, under another parent, or under another filter means
/// nothing in the walk replaying it, and seeking into that walk with it would report an
/// arbitrary slice of the collection instead of the page after the one handed out.
pub fn cursor_scope(listing: &str, narrowed_by: &str) -> String {
    format!("{listing}{CURSOR_FIELD_SEPARATOR}{narrowed_by}")
}

/// The pagination cursor for a page of `scope` that starts at the store key `start_at`
/// (an event integration's name, an application's or data integration's id).
///
/// The position travels INSIDE the token — nothing is kept on the side to look up — so
/// what tells a token this service issued from a value a caller assembled is the
/// authenticator over it under the secret the store drew from the system's randomness
/// and never reveals ([`PageTokenKey::mint`]). A caller can therefore read the token but
/// cannot author one, which is what makes a `NextToken` a position this service offered
/// rather than any value of the right shape.
///
/// Rendered hexadecimal, as every token of this service always was, so a cursor travels
/// unchanged in the query string the listings are bound to.
pub fn encode_cursor(token_key: &PageTokenKey, scope: &str, start_at: &str) -> String {
    ::hex::encode(token_key.mint(&cursor_payload(scope, start_at)))
}

/// What a cursor of `scope` authenticates: the scope's fixed-width digest, then the
/// inclusive start key the page resumes at. Written by [`encode_cursor`] and read back by
/// [`decode_cursor`] through this one spelling, so the two cannot disagree about where
/// the key begins — the digest is the same width whatever the scope holds, so the token
/// a listing hands out measures what this service's own key and digest take and not what
/// the request that asked for it carried.
fn cursor_payload(scope: &str, start_at: &str) -> String {
    format!(
        "{}{start_at}",
        ::service_common::page_tokens::scope_digest(scope)
    )
}

/// The inclusive start key a cursor minted by [`encode_cursor`] for `scope` carries, or
/// `None` when the token was not minted by this service for that listing: a value that
/// is not hexadecimal, one too short to carry an authenticator, one whose authenticator
/// this store's secret does not verify (a hand-made token included, however exactly it
/// has an issued token's shape), one minted by another listing or under another parent or
/// filter, and one carrying no start key at all.
///
/// A handler refuses every one of them with its modelled validation error rather than
/// reading it as "from the beginning" or seeking to a position nothing was reported at.
pub fn decode_cursor(token_key: &PageTokenKey, token: &str, scope: &str) -> Option<String> {
    let payload = token_key.cursor_of(&::hex::decode(token).ok()?)?;
    let start_at = payload.strip_prefix(&cursor_payload(scope, ""))?;
    (!start_at.is_empty()).then(|| start_at.to_string())
}

/// The number of records one page of a listing holds, for the `MaxResults` the request
/// carried.
///
/// A request that asks for no page size gets [`DEFAULT_MAX_RESULTS`]; a `MaxResults`
/// that is no `usize` at all falls back to the same default rather than wrapping into a
/// huge page. Here beside [`encode_cursor`] and [`decode_cursor`] so every listing of
/// this service derives its page size the same way.
pub fn page_size(max_results: Option<i32>) -> usize {
    max_results.map_or(DEFAULT_MAX_RESULTS, |max| {
        usize::try_from(max).unwrap_or(DEFAULT_MAX_RESULTS)
    })
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsAppintegrationsAmazonappintegrationserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsAppintegrationsAmazonappintegrationserviceState>)
}

#[cfg(test)]
mod tests {
    //! The bound a wire test cannot see: an idempotency index never grows past its
    //! ceiling, however many distinct `ClientToken`s a caller cycles through — for every
    //! index whose key a caller supplies, which [`caller_keyed_indexes`] is the census
    //! of.

    use super::*;

    type State = ComAmazonawsAppintegrationsAmazonappintegrationserviceState;
    /// One index's write, as the create that owns it calls it.
    type Remember = fn(&mut State, String, String);
    /// The same index, read back.
    type Index = fn(&State) -> &BTreeMap<String, String>;

    /// Every index of this service whose key is the caller's `ClientToken`, each with
    /// the create's writer, its own ceiling and its own store — one row per
    /// `MAX_REMEMBERED_*` constant.
    ///
    /// The ONE census the tests of the bound are driven by, so no test can state the
    /// rule for a narrower set of indexes than the crate holds: a further caller-keyed
    /// index is added here once and every test below then covers it.
    fn caller_keyed_indexes() -> [(&'static str, usize, Remember, Index); 4] {
        [
            (
                "the application index",
                MAX_REMEMBERED_APPLICATION_CLIENT_TOKENS,
                State::remember_application_client_token,
                |state| &state.application_idempotency,
            ),
            (
                "the event integration index",
                MAX_REMEMBERED_EVENT_CLIENT_TOKENS,
                State::remember_event_client_token,
                |state| &state.idempotency,
            ),
            (
                "the data integration index",
                MAX_REMEMBERED_CLIENT_TOKENS,
                State::remember_client_token,
                |state| &state.data_integration_idempotency,
            ),
            (
                "the association index",
                MAX_REMEMBERED_ASSOCIATION_CLIENT_TOKENS,
                State::remember_association_client_token,
                |state| &state.data_integration_association_idempotency,
            ),
        ]
    }

    /// RULE: EVERY `ClientToken` index of this service is written through the one bound
    /// [`remember_minted_resource`] holds — at the ceiling the entries whose minted
    /// resource is no longer stored are dropped, and the token is then remembered in the
    /// room that freed. The rows are [`caller_keyed_indexes`], each with its own ceiling
    /// and its own store: the eviction branch of the shared body, which a wire test
    /// cannot reach because filling an index to its ceiling takes as many creates as the
    /// store itself holds.
    #[test]
    fn every_index_evicts_the_entries_whose_resource_is_gone_at_its_ceiling() {
        for (case, ceiling, remember, index) in caller_keyed_indexes() {
            let mut state = State::default();
            // A create/delete loop: nothing the tokens minted is in the store by the
            // time the next token arrives, which is the shape that would grow an
            // unbounded index. One more than the ceiling, so the eviction runs.
            for entry in 0..=ceiling {
                remember(&mut state, format!("token-{entry}"), format!("minted-{entry}"));
                assert!(
                    index(&state).len() <= ceiling,
                    "case {case} at entry {entry}: expected at most {ceiling} remembered \
                     tokens, got {}",
                    index(&state).len()
                );
            }
            assert_eq!(
                index(&state).len(),
                1,
                "case {case}: expected the eviction at the ceiling to have dropped every \
                 entry whose resource is gone, leaving the newest token alone, got {} \
                 entries",
                index(&state).len()
            );
            let newest = format!("token-{ceiling}");
            let minted = format!("minted-{ceiling}");
            assert_eq!(
                index(&state).get(&newest).map(String::as_str),
                Some(minted.as_str()),
                "case {case}: expected the token the eviction made room for to be \
                 remembered as {minted}, got {:?}",
                index(&state).get(&newest)
            );
        }
    }

    /// RULE: each create's `ClientToken` is remembered in the index of the resource IT
    /// mints and in no other, so the rows of [`caller_keyed_indexes`] are four distinct
    /// indexes rather than fewer counted twice — which is what makes a census of them a
    /// statement about the whole set. Rows are every pair of indexes.
    #[test]
    fn each_create_writes_its_own_index_and_no_other() {
        let census = caller_keyed_indexes();
        for (case, _, remember, _) in census {
            let mut state = State::default();
            remember(&mut state, "a-token".to_string(), "minted".to_string());
            for (other_case, _, _, other_index) in census {
                let expected = usize::from(other_case == case);
                assert_eq!(
                    other_index(&state).len(),
                    expected,
                    "case {case} written, {other_case} read: expected {expected} \
                     remembered token(s) there, got {}",
                    other_index(&state).len()
                );
            }
        }
    }

    /// RULE: remembering a token is bounded. Every entry a caller can add is for a
    /// resource it created; once the index is full of entries whose resource is gone,
    /// those are dropped, and a token is never remembered past the ceiling — so a
    /// create/delete loop carrying a fresh token each time cannot grow the index
    /// without end. Every index of [`caller_keyed_indexes`], because every one of those
    /// keys is caller-supplied.
    ///
    /// Where the test above checks the single eviction AT the ceiling, this one carries
    /// fresh tokens for twice as many cycles as the index holds, so the index is filled
    /// to its ceiling, emptied by the eviction and filled again: the bound is asserted
    /// across MORE THAN ONE eviction rather than over the first one.
    #[test]
    fn an_idempotency_index_never_grows_past_its_ceiling() {
        for (case, ceiling, remember, index) in caller_keyed_indexes() {
            let mut state = State::default();
            // How often the index stood exactly AT its ceiling, which is the cycle the
            // next write evicts on: it says the loop really filled the index and really
            // crossed that branch, rather than a writer that stores nothing satisfying
            // the bound below.
            let mut at_the_ceiling = 0_usize;
            for cycle in 0..2 * ceiling + 25 {
                // A create/delete loop: the record is never there by the time the next
                // token arrives, which is the shape that would grow an unbounded index.
                remember(&mut state, format!("token-{cycle}"), format!("minted-{cycle}"));
                let held = index(&state).len();
                assert!(
                    held <= ceiling,
                    "case {case} at cycle {cycle}: expected at most {ceiling} remembered \
                     tokens, got {held}"
                );
                if held == ceiling {
                    at_the_ceiling += 1;
                }
            }
            assert!(
                at_the_ceiling >= 2,
                "case {case}: the loop must fill the index to {ceiling}, have the eviction \
                 empty it and fill it again, so the bound is asserted across more than one \
                 eviction, got {at_the_ceiling} cycle(s) at the ceiling"
            );
        }
    }

    /// RULE: a token the index has room for is remembered, so bounding it does not stop
    /// idempotency working — in every index of [`caller_keyed_indexes`]. Rows differ in
    /// the index written and in the token's length, including the modelled maximum
    /// (`ClientToken`, `len 1..2048`).
    #[test]
    fn a_token_the_index_has_room_for_is_remembered() {
        for (index_case, _, remember, index) in caller_keyed_indexes() {
            let mut state = State::default();
            for (case, token, minted) in [
                ("a short token", "t1".to_string(), "minted-1"),
                ("a longer token", "retry-token-0001".to_string(), "minted-2"),
                (
                    "a token at the modelled maximum length",
                    "t".repeat(2048),
                    "minted-3",
                ),
            ] {
                remember(&mut state, token.clone(), minted.to_string());
                assert_eq!(
                    index(&state).get(&token).map(String::as_str),
                    Some(minted),
                    "case {index_case} / {case:?}: expected the token to resolve to \
                     {minted}, got {:?}",
                    index(&state).get(&token)
                );
            }
        }
    }

    /// RULE: a page cursor names a position in ONE sequence of ONE store, so the codec
    /// answers a start key only for a token THIS store minted for THAT scope, and `None`
    /// for every other value — which is what makes a listing refuse a position it never
    /// offered instead of seeking to it. Rows differ along what the rule generalises over:
    /// the scope (listing and the parent or filter narrowing it), the start key's form and
    /// length, and the store the token came from.
    #[test]
    fn a_cursor_is_a_position_only_in_the_sequence_and_store_that_minted_it() {
        let store = ComAmazonawsAppintegrationsAmazonappintegrationserviceState::default();
        let other_store = ComAmazonawsAppintegrationsAmazonappintegrationserviceState::default();
        let key = store.page_token_key;
        let scopes = [
            cursor_scope("ListApplications", ""),
            cursor_scope("ListApplications", APPLICATION_TYPE_SERVICE),
            cursor_scope("ListEventIntegrations", ""),
            cursor_scope("ListApplicationAssociations", "an-application-id"),
            cursor_scope("ListApplicationAssociations", "another-application-id"),
        ];
        let start_keys = [
            "a",
            "11111111-2222-4333-8444-555555555555",
            "an event integration name with spaces",
            &"n".repeat(255),
        ];

        for scope in &scopes {
            for start_at in start_keys {
                let token = encode_cursor(&key, scope, start_at);
                assert_eq!(
                    decode_cursor(&key, &token, scope).as_deref(),
                    Some(start_at),
                    "case {scope:?} / {start_at:?}: expected the minted cursor to carry its own \
                     start key, got {:?}",
                    decode_cursor(&key, &token, scope)
                );
                assert_eq!(
                    decode_cursor(&other_store.page_token_key, &token, scope),
                    None,
                    "case {scope:?} / {start_at:?}: expected a cursor of another store to name no \
                     position, got {:?}",
                    decode_cursor(&other_store.page_token_key, &token, scope)
                );
                for other_scope in scopes.iter().filter(|other| *other != scope) {
                    assert_eq!(
                        decode_cursor(&key, &token, other_scope),
                        None,
                        "case {scope:?} / {start_at:?}: expected the cursor to name no position in \
                         {other_scope:?}, got {:?}",
                        decode_cursor(&key, &token, other_scope)
                    );
                }
            }
        }

        // Values a caller can assemble, including the hexadecimal of a start key itself and
        // one with the exact width of a minted token.
        let scope = &scopes[0];
        let minted = encode_cursor(&key, scope, "11111111-2222-4333-8444-555555555555");
        let (head, last) = minted.split_at(minted.len() - 1);
        let flipped = format!("{head}{}", if last == "0" { "1" } else { "0" });
        for (case, token) in [
            ("text that is not hexadecimal", "not-a-token".to_string()),
            ("hexadecimal of an odd width", "abc".to_string()),
            ("hexadecimal of bytes that are no utf-8", "ff".to_string()),
            ("hexadecimal of a start key itself", ::hex::encode("z")),
            (
                "a run of hexadecimal as wide as a minted token",
                "61".repeat(minted.len() / 2),
            ),
            ("a minted token with one digit changed", flipped),
            (
                "a minted token cut in half",
                minted[..minted.len() / 2].to_string(),
            ),
            ("a cursor carrying no start key", encode_cursor(&key, scope, "")),
        ] {
            assert_eq!(
                decode_cursor(&key, &token, scope),
                None,
                "case {case:?}: expected the assembled value to name no position, got {:?}",
                decode_cursor(&key, &token, scope)
            );
        }
    }
}
