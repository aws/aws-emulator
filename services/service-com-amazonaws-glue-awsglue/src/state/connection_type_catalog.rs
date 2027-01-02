// SPDX-License-Identifier: CC0-1.0

//! The CONNECTION TYPES this service serves, and what each one is configured with.
//!
//! `DescribeConnectionType` answers "full details of the supported options for a given
//! connection type in Glue", so the types it serves are the types a connection can be
//! created with: the values of the model's `ConnectionType` enum
//! ([`crate::ops::types::CONNECTION_TYPE_VALUES`]), which is the key space of
//! `ConnectionInput$ConnectionType`. A name outside that set names no connection type at
//! all, and a read of it is refused rather than answered.
//!
//! What a type is configured with is the CATALOG ENTRY recorded for that type
//! ([`ConnectionTypeEntry`], in [`entries`]): the entry carries the type's own PUBLISHED data
//! — the vendor id its connector is published under, the categories it is filed in, the
//! authentication types a connection of it may be created with, the data operations and
//! compute environments it supports and the capability flags published beside them — so two
//! types reached the same way still answer differently where the service publishes different
//! things about them, and a name with no entry is no connection type at all.
//!
//! The DESCRIPTORS of an entry's properties follow the connectivity FAMILY the entry names
//! ([`ConnectionFamily`]), because the model's own key spaces state those per way of
//! reaching a source rather than per product: a connection's properties are keyed by
//! `ConnectionPropertyKey` (the key of the `ConnectionProperties` map `CreateConnection`
//! takes), its physical requirements by the members of `PhysicalConnectionRequirements`,
//! and its authentication by the members of `AuthenticationConfigurationInput` and the
//! structures beneath it. What a brief PUBLISHES about a type follows the entry alone: the
//! family decides no vendor id, category, description or capability, because the catalog
//! publishes each of those per type. The per-compute-environment configuration is one entry
//! per environment the TYPE is published as supporting.
//!
//! None of this is per-account state: these are the connectors the service itself ships, so
//! every caller is served the same description of them. A CUSTOM connection type is the
//! other kind — an account-level record written by `RegisterConnectionType`, carrying its
//! own REST configuration — and is described from that record, not from here. The one thing
//! this module states about such a type is what follows from the way the custom namespace
//! reaches a source at all, which is a property of that namespace rather than of any account's
//! record ([`published_compute_environments`]).

use std::collections::HashMap;

use super::{
    is_custom_connection_type, AUTHENTICATION_TYPE_BASIC, AUTHENTICATION_TYPE_CUSTOM,
    AUTHENTICATION_TYPE_OAUTH2, CUSTOM_CONNECTION_FAMILY,
};
use crate::ops::types::{
    AllowedValue, AuthConfiguration, Capabilities, ComputeEnvironmentConfiguration,
    ConnectorAuthenticationConfiguration, Property, RestConfiguration, Validation,
};

mod connectors;
mod entries;
mod environments;
mod provider_api_connectors;
mod publication;
mod published_rest_connectors;

#[cfg(test)]
mod published_catalog_tests;

pub use connectors::*;
pub use entries::*;
pub use environments::*;
pub use publication::*;
pub use published_rest_connectors::*;

/// The `AuthenticationType` whose credentials are the caller's own IAM identity, so the
/// connection carries none: the fourth of the modelled `AuthenticationType` values, beside
/// the three the connection tests already name ([`AUTHENTICATION_TYPE_BASIC`]).
pub const AUTHENTICATION_TYPE_IAM: &str = "IAM";

/// The modelled `AuthenticationType` values in the order the MODEL declares them
/// (`smithy_query(query="shape", shape="AuthenticationType")` answers `BASIC`, `OAUTH2`,
/// `CUSTOM`, `IAM`), which is the order a COMPUTE ENVIRONMENT's configuration publishes the
/// types a connection reached from it may be created with in
/// ([`published_authentication_order`]).
const DECLARED_AUTHENTICATION_TYPES: &[&str] = &[
    AUTHENTICATION_TYPE_BASIC,
    AUTHENTICATION_TYPE_OAUTH2,
    AUTHENTICATION_TYPE_CUSTOM,
    AUTHENTICATION_TYPE_IAM,
];

/// `supported` as a compute environment's configuration publishes it: the same authentication
/// types, ordered as the model declares the `AuthenticationType` values
/// ([`DECLARED_AUTHENTICATION_TYPES`]).
///
/// A configuration publishes the types its own driver admits as a SET of modelled values, so the
/// order is the model's and not the order the TYPE's own catalog row lists them in — that order
/// is the one the `AuthenticationType` descriptor's allowed values and the capabilities follow,
/// which is why a connector whose row publishes the mechanism its provider authenticates an
/// account by first still reports the modelled order in each of its environments. A value the
/// model does not declare keeps its place after the declared ones, so nothing is dropped.
fn published_authentication_order(supported: Vec<String>) -> Vec<String> {
    let mut ordered = supported;
    ordered.sort_by_key(|kind| {
        DECLARED_AUTHENTICATION_TYPES
            .iter()
            .position(|declared| *declared == kind)
            .unwrap_or(DECLARED_AUTHENTICATION_TYPES.len())
    });
    ordered
}

/// The `__type` tag the connection-type catalog writes onto a nested `Property`, i.e. that
/// structure's own Smithy shape name, unqualified — the same rule the Data Catalog's own
/// tags follow ([`crate::state::PRINCIPAL_PERMISSIONS_TYPE_TAG`]), so a client that
/// dispatches on the tag can identify each entry of the document.
pub const PROPERTY_TYPE_TAG: &str = "Property";

/// The `__type` tag the connection-type catalog writes onto a nested `AuthConfiguration`.
/// See [`PROPERTY_TYPE_TAG`].
const AUTH_CONFIGURATION_TYPE_TAG: &str = "AuthConfiguration";

/// The `__type` tag the connection-type catalog writes onto a nested `Capabilities`. See
/// [`PROPERTY_TYPE_TAG`].
const CAPABILITIES_TYPE_TAG: &str = "Capabilities";

/// The `__type` tag it writes onto a nested `ComputeEnvironmentConfiguration`. See
/// [`PROPERTY_TYPE_TAG`].
const COMPUTE_ENVIRONMENT_CONFIGURATION_TYPE_TAG: &str = "ComputeEnvironmentConfiguration";

/// The `__type` tag the connection-type catalog writes onto a nested `RestConfiguration`,
/// the one structure of the document only a REGISTERED type carries. See
/// [`PROPERTY_TYPE_TAG`].
pub const REST_CONFIGURATION_TYPE_TAG: &str = "RestConfiguration";

/// The `__type` tag it writes onto the nested `ConnectorAuthenticationConfiguration` a read
/// of a REGISTERED type reports the registration's own declaration as. See
/// [`PROPERTY_TYPE_TAG`].
pub const CONNECTOR_AUTHENTICATION_CONFIGURATION_TYPE_TAG: &str =
    "ConnectorAuthenticationConfiguration";

/// The phase of a connection's life at which a property's value is supplied: when the
/// connection is CREATED, which is when every property the connection ITSELF carries is
/// stated — the properties of its own configuration and the credentials it is reached with.
/// The options a Spark script passes the source and the placement a VPC states are not
/// properties of the connection's creation, so neither reports a phase.
pub const PHASE_CONNECTION_CREATION: &str = "CONNECTION_CREATION";

/// The phase of a connection's life at which a value the SERVICE supplies is supplied: the
/// authentication exchange itself, which is where a credential descriptor the caller only
/// READS takes its value — the address the user is sent to, the scope the token is asked
/// for, the client application this service registered with the provider. Such a value is no
/// part of the create, so it is reported at this phase rather than at the create's
/// ([`PHASE_CONNECTION_CREATION`]).
pub const PHASE_AUTHENTICATION: &str = "AUTHENTICATION";

/// The OAuth2 grant whose leg sends the user to the provider's authorization server for a
/// single-use code, one of the modelled `OAuth2GrantType` values: the grant whose own fields
/// the catalog reports as conditionally required ([`required_for_grants`]).
pub const OAUTH2_GRANT_AUTHORIZATION_CODE: &str = "AUTHORIZATION_CODE";

/// The OAuth2 grant that obtains a token from the provider with the client application's own
/// credentials and sends no user to an authorization server, one of the modelled
/// `OAuth2GrantType` values: the grant a connector whose provider authorizes its CLIENT rather
/// than a user records as its own ([`ConnectorProfile::grant`]).
pub const OAUTH2_GRANT_CLIENT_CREDENTIALS: &str = "CLIENT_CREDENTIALS";

/// The OAuth2 grant that obtains an access token by presenting a refresh token the provider
/// issued earlier, one of the modelled `OAuth2GrantType` values: the grant a connector whose
/// provider hands the caller such a token records as its own ([`ConnectorProfile::grant`]).
pub const OAUTH2_GRANT_REFRESH_TOKEN: &str = "REFRESH_TOKEN";

/// The OAuth2 grant that obtains an access token by presenting a signed assertion for the
/// subject it authorizes, one of the modelled `OAuth2GrantType` values: the grant a connector
/// whose provider takes such an assertion admits beside its own
/// ([`PropertySpec::due_of_the_grants`] states which of its parameters that leg calls for).
pub const OAUTH2_GRANT_JWT_BEARER: &str = "JWT_BEARER";

/// The member of the OAuth2 configuration a conditional requirement is decided by, which is
/// the key such a condition names the grant under: `OAuth2Properties$OAuth2GrantType`, "the
/// OAuth2 grant type", so a client reading a condition addresses the same member a create
/// states the grant in.
const OAUTH2_GRANT_TYPE_CONDITION: &str = "OAuth2GrantType";

/// The type of a property's VALUE, named by the modelled `FieldDataType` values
/// ([`crate::ops::types::FIELD_DATA_TYPE_VALUES`]) — the one vocabulary this service names data
/// types in. A property of this document carries its value as TEXT whichever part of the
/// catalog publishes the descriptor and whichever values it admits: the values a create and a
/// job state are the strings of a property map, so a descriptor admitting the two boolean
/// literals publishes those literals as the text it admits and this type beside them — except
/// where the catalog records the value's own type for that property instead
/// ([`boolean_valued`]), which it records per property as it records everything else of a
/// descriptor.
pub const DATA_TYPE_STRING: &str = "STRING";

/// The type of a property whose value is a CHOICE between two states rather than text the
/// caller writes; see [`DATA_TYPE_STRING`].
pub const DATA_TYPE_BOOLEAN: &str = "BOOLEAN";

/// The two values a property that takes a boolean admits, which is what such a descriptor
/// publishes as the text its value may be written as.
const BOOLEAN_VALUES: [&str; 2] = ["true", "false"];

/// A validation that matches a property's value against patterns: the kind of check the
/// catalog declares for a value that has to be written in one form.
pub const VALIDATION_TYPE_REGEX: &str = "REGEX";

/// The three capability FLAGS both connection-type reads publish for a type, beside the three
/// supported-* lists of its [`Capabilities`] document.
///
/// They are published PER TYPE, like the lists: the catalog states of each connector whether a
/// federated catalog can query it, whether its traffic may be routed through a proxy of the
/// caller's and whether the service authorizes it itself — so a connector the service SHIPS
/// carries the flags its own catalog row records ([`ConnectionTypeEntry`]), and a connector an
/// account REGISTERED the ones its registration states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityFlags {
    /// Whether a federated catalog can query a connection of the type.
    pub catalog_federation: bool,
    /// Whether the type's traffic may be routed through a proxy of the caller's.
    pub custom_http_proxy: bool,
    /// Whether the service authorizes a connection of the type itself.
    pub service_managed_authorization: bool,
}

/// The capabilities of a connection type as the catalog REPORTS them: the three supported-*
/// lists, the three capability flags published beside them, and the shape tag
/// ([`CAPABILITIES_TYPE_TAG`]).
///
/// The one place the lists and the flags are turned into a reported document, so
/// `DescribeConnectionType` and `ListConnectionTypes` cannot report the same capabilities
/// differently. Nothing here is computed FROM the lists: every value is the one its caller
/// holds for that type, because the catalog publishes each of them per type.
///
/// These THREE are the flags filled in here, and no other: the fourth flag the catalog records
/// — whether the connector retrieves the resources of its source — is stated beside them by
/// whichever read publishes it ([`listed_capabilities`]), because the value of that one is
/// recorded per type as well.
#[must_use]
pub fn reported_capabilities(
    supported_authentication_types: Vec<String>,
    supported_data_operations: Vec<String>,
    supported_compute_environments: Vec<String>,
    flags: CapabilityFlags,
) -> Capabilities {
    Capabilities {
        supported_authentication_types,
        supported_data_operations,
        supported_compute_environments,
        supports_catalog_federation: Some(flags.catalog_federation),
        supports_custom_http_proxy: Some(flags.custom_http_proxy),
        supports_service_managed_authorization: Some(flags.service_managed_authorization),
        supports_resource_retrieval: None,
        __type: Some(CAPABILITIES_TYPE_TAG.to_string()),
    }
}

/// The capability document a connection-type read publishes for one type: the three flags every
/// such document carries ([`reported_capabilities`]) and, beside them, whether the connector
/// RETRIEVES the resources of its source — enumerates the entities reachable through it, rather
/// than reading the one entity a job names.
///
/// Both reads publish that capability for EVERY type they answer, with the value the catalog
/// records for that type ([`ConnectionTypeEntry::supports_resource_retrieval`]): it is the
/// discovery document a client gates its connector choice on, so a capability left out of it
/// would read false by omission — and a read of one type cannot state less about that type than
/// a listing of every type does. This service holds a route to no connector's resources, so the
/// catalog records every type it serves as retrieving none.
#[must_use]
pub fn listed_capabilities(
    mut capabilities: Capabilities,
    retrieves_resources: bool,
) -> Capabilities {
    capabilities.supports_resource_retrieval = Some(retrieves_resources);
    capabilities
}

/// The capabilities a READ of a connector an account REGISTERED reports: the flags every
/// connection type carries ([`reported_capabilities`]) and, beside them, whether the connector
/// retrieves the resources of its source.
///
/// This service holds a route to no connector's resources, so such a connector reports the flag
/// as retrieving none, for the same reason nothing is reported as supporting a proxy of the
/// caller's.
#[must_use]
pub fn registered_connector_capabilities(capabilities: Capabilities) -> Capabilities {
    listed_capabilities(capabilities, false)
}

/// The Glue Spark runtime, one of the modelled `ComputeEnvironment` values
/// ([`crate::ops::types::COMPUTE_ENVIRONMENT_VALUES`]).
const COMPUTE_ENVIRONMENT_SPARK: &str = "SPARK";
/// The Glue Python shell runtime; see [`COMPUTE_ENVIRONMENT_SPARK`].
const COMPUTE_ENVIRONMENT_PYTHON: &str = "PYTHON";
/// The Athena runtime; see [`COMPUTE_ENVIRONMENT_SPARK`].
const COMPUTE_ENVIRONMENT_ATHENA: &str = "ATHENA";

/// A read of the data source, one of the modelled `DataOperation` values
/// ([`crate::ops::types::DATA_OPERATION_VALUES`]).
const DATA_OPERATION_READ: &str = "READ";
/// A write to the data source; see [`DATA_OPERATION_READ`].
const DATA_OPERATION_WRITE: &str = "WRITE";

/// A property the caller supplies, one of the modelled `PropertyType` values
/// ([`crate::ops::types::PROPERTY_TYPE_VALUES`]).
const PROPERTY_TYPE_USER_INPUT: &str = "USER_INPUT";
/// A property whose value is a credential; see [`PROPERTY_TYPE_USER_INPUT`].
const PROPERTY_TYPE_SECRET: &str = "SECRET";
/// A property the service itself supplies, which the caller reads rather than sets; see
/// [`PROPERTY_TYPE_USER_INPUT`].
const PROPERTY_TYPE_READ_ONLY: &str = "READ_ONLY";

/// How a connection of some type REACHES its data source. Every connection type the
/// service serves belongs to exactly one family, and the family decides the property,
/// option and physical-placement descriptors the type is described with, together with the
/// compute environments that can use it — two engines reached over JDBC are configured with
/// the same keys. What the family does NOT decide is the type's own catalog data: the
/// source it reaches and the credentials it takes come from the type's
/// [`ConnectionTypeEntry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionFamily {
    /// A data store reached over JDBC by a JDBC URL the caller writes out: the legacy
    /// `JDBC` kind the Data Catalog has always carried.
    GenericJdbc,
    /// A relational engine reached over JDBC by host, port and database name.
    Relational,
    /// A document store reached by one connection URL.
    DocumentStore,
    /// A record stream reached by its bootstrap servers.
    Stream,
    /// A file transfer endpoint reached by host and port.
    FileTransfer,
    /// An Amazon Web Services service reached with the caller's own IAM identity, which
    /// carries no credentials of its own.
    AwsService,
    /// A path into a VPC that carries no data source of its own, so what it is configured
    /// with is its physical placement alone.
    Network,
    /// A connector the customer supplies or subscribes to in Amazon Web Services
    /// Marketplace, which brings its own driver.
    Connector,
    /// A REST data source — a SaaS application or an HTTPS-reached store — read through its
    /// own API.
    RestSource,
    /// The engine a catalog view's Amazon Redshift dialect is validated against.
    ViewValidationRedshift,
    /// The engine a catalog view's Athena dialect is validated against.
    ViewValidationAthena,
}

/// The family `connection_type` is reached by, or `None` when it is no connection type this
/// service serves — read off that type's catalog entry
/// ([`connection_type_entry`]), which is the only place a type is recorded.
pub fn connection_type_family(connection_type: &str) -> Option<ConnectionFamily> {
    connection_type_entry(connection_type).map(|entry| entry.family)
}

/// The authentication the SERVICE supplies for a connection of `connection_type` whose create
/// states none, or `None` wherever the credentials are the client's to state.
///
/// A create states credentials in `AuthenticationConfigurationInput`, and a type the catalog
/// publishes as reachable with the caller's own identity ALONE
/// ([`AUTHENTICATION_TYPE_IAM`]) leaves it nothing to state: such a connection "carries no
/// credentials of its own", so the one authentication it is reached with is known from the
/// type and is what a read of the connection reports. A type published with any other
/// authentication type, or with a choice of several, is reached with credentials only the
/// client holds, so a create that states none leaves the connection with no authentication
/// configuration at all.
pub fn service_supplied_authentication_type(connection_type: &str) -> Option<&'static str> {
    match connection_type_entry(connection_type)?.authentication_types {
        [published] if *published == AUTHENTICATION_TYPE_IAM => Some(AUTHENTICATION_TYPE_IAM),
        _ => None,
    }
}

/// Whether a connection of `connection_type` whose definition states `stated` as its
/// `AuthenticationType` carries NO credentials of its own, i.e. is reached with the identity
/// the caller's credentials speak for: either the definition states that authentication and the
/// catalog publishes it for the type, or the definition states none and the type is published
/// as taking it alone ([`service_supplied_authentication_type`]).
pub fn carries_no_credentials(connection_type: &str, stated: Option<&str>) -> bool {
    match stated {
        Some(stated) => {
            stated == AUTHENTICATION_TYPE_IAM
                && connection_type_entry(connection_type).is_some_and(|entry| {
                    entry
                        .authentication_types
                        .contains(&AUTHENTICATION_TYPE_IAM)
                })
        }
        None => service_supplied_authentication_type(connection_type).is_some(),
    }
}

/// The compute environments the service PUBLISHES for `connection_type`
/// (`Capabilities$SupportedComputeEnvironments`, which both connection-type reads answer), or
/// `None` for a name outside both namespaces the service publishes a connection type in.
///
/// The published set is read off the type wherever that type is recorded, because the set the
/// service advertises has two halves: a connector the service SHIPS publishes its own recorded
/// value ([`ConnectionTypeEntry::compute_environments`]), and a connector an ACCOUNT registered
/// publishes what the way its source is reached allows
/// ([`ConnectionFamily::supported_compute_environments`]) — a registration declares no
/// environment of its own, and every type in the custom namespace
/// ([`is_custom_connection_type`]) reaches its source the one way that namespace admits.
///
/// So the answer for a name in the CUSTOM namespace is the namespace's, not one account's
/// record: this states what a connection of such a type is usable from, which is the same for
/// every registration, and it answers nothing about whether this account holds a registration
/// under that name. Whether the type EXISTS is resolved where that question belongs — the
/// registry a read of one type and the admission check of a create both consult
/// (`crate::state::registered_connection_type`) — so no caller learns existence from here.
pub fn published_compute_environments(connection_type: &str) -> Option<Vec<String>> {
    match connection_type_entry(connection_type) {
        Some(entry) => Some(published_values(entry.compute_environments)),
        None if is_custom_connection_type(connection_type) => {
            Some(CUSTOM_CONNECTION_FAMILY.supported_compute_environments())
        }
        None => None,
    }
}

/// The compute environments a connection of `connection_type` is compatible with
/// (`Connection$CompatibleComputeEnvironments`, "a list of compute environments compatible
/// with the connection"), or `None` for a type published as usable from none at all.
///
/// What a connection is used FROM is a Glue runtime: the environments the service publishes
/// the type's connector for ([`published_compute_environments`]), with the federated-catalog
/// one dropped where the type is published for ANOTHER environment beside it. A federated
/// catalog reaches such a source through the catalog federation registered for it rather than
/// through the connection, so that environment is published for the TYPE
/// (`DescribeConnectionType` / `ListConnectionTypes` report it in their `Capabilities`, with
/// the properties a federated query spills through) and is not one a connection of a type
/// usable from a Glue runtime too is reported compatible with.
///
/// A type published for the federated catalog ALONE is the other half of that rule: it is
/// reachable only that way, so a connection of it reports that one environment rather than
/// none — a connection is compatible with no fewer environments than its type is usable from.
pub fn compatible_compute_environments(connection_type: &str) -> Option<Vec<String>> {
    let published = published_compute_environments(connection_type)?;
    if published.is_empty() {
        return None;
    }
    let beside_the_federation: Vec<String> = published
        .iter()
        .filter(|environment| *environment != COMPUTE_ENVIRONMENT_ATHENA)
        .cloned()
        .collect();
    match beside_the_federation.is_empty() {
        true => Some(published),
        false => Some(beside_the_federation),
    }
}

/// Everything `DescribeConnectionType` reports about one connection type — a connector the
/// service itself ships ([`describe_connection_type`]) or one this account registered
/// ([`RegisteredConnectionTypeEntry::details`]).
#[derive(Debug, Clone)]
pub struct ConnectionTypeDetails {
    /// The type described, as the request named it.
    pub connection_type: String,
    /// What a connection of this type connects to, or `None` where nothing states it — a
    /// custom type whose registration carried no `Description`.
    pub description: Option<String>,
    /// The authentication types, data operations and compute environments it supports.
    pub capabilities: Capabilities,
    /// The properties a create of this type sets in `ConnectionInput$ConnectionProperties`.
    pub connection_properties: HashMap<String, Property>,
    /// The options a Spark ETL script passes this connection's data source.
    pub connection_options: HashMap<String, Property>,
    /// How credentials are supplied, or `None` for a type that takes none.
    pub authentication_configuration: Option<AuthConfiguration>,
    /// One entry per compute environment the type supports.
    pub compute_environment_configurations: HashMap<String, ComputeEnvironmentConfiguration>,
    /// Where in a VPC the connection sits: the placement every connection may state.
    pub physical_connection_requirements: HashMap<String, Property>,
    /// The create properties the ATHENA runtime addresses by keys of its own, under those
    /// keys — the properties "specific to the Athena compute environment" — or `None` where
    /// that runtime addresses every property by the key the create states it under.
    pub athena_connection_properties: Option<HashMap<String, Property>>,
    /// The same for the Python shell runtime; see [`Self::athena_connection_properties`].
    pub python_connection_properties: Option<HashMap<String, Property>>,
    /// The same for the Spark runtime; see [`Self::athena_connection_properties`].
    pub spark_connection_properties: Option<HashMap<String, Property>>,
    /// How the connector's requests and responses are interpreted, which a type carries
    /// only where it was REGISTERED with one (`RegisterConnectionType`): `None` for every
    /// connector the service itself ships.
    pub rest_configuration: Option<RestConfiguration>,
    /// The authentication the connector itself declares, which a type carries only where a
    /// registration declared it: the declaration the descriptors of
    /// [`Self::authentication_configuration`] are composed from, reported beside them.
    pub connector_authentication_configuration: Option<ConnectorAuthenticationConfiguration>,
    /// The human-readable name of the type, as the catalog publishes it.
    pub display_name: Option<String>,
    /// The vendor id of the connector, or `None` where nothing states one — a type an
    /// account registered, whose registration names no vendor.
    pub vendor: Option<String>,
    /// The categories the type belongs to, which a caller filters the types by.
    pub categories: Vec<String>,
    /// Where the service's own documentation describes what a connection of this type is
    /// configured with, or `None` for a connector it neither maintains nor documents — one
    /// the source's own vendor publishes, or one an account registered. The same address the
    /// LISTING of the types publishes for it ([`ConnectionTypeSummary::documentation_url`]),
    /// so the two reads cannot name different pages.
    pub documentation_url: Option<String>,
}

/// What a LISTING of the service's connection types reports about ONE of them: the type's
/// own identity, what a connection of it connects to and what it supports.
///
/// These are the three things the service states about a connection type whichever kind it
/// is, so a listing and a read of one type are composed from the SAME summary
/// ([`ConnectionTypeEntry::summary`] for a connector the service ships,
/// [`RegisteredConnectionTypeEntry::summary`] for one this account registered) and cannot
/// disagree about them. What a read adds beyond the summary is the per-property descriptors
/// of the create, which a listing does not report ([`ConnectionTypeDetails`]).
#[derive(Debug, Clone)]
pub struct ConnectionTypeSummary {
    /// The type summarised, as the service records its name.
    pub connection_type: String,
    /// What a connection of this type connects to, or `None` where nothing states it — a
    /// custom type whose registration carried no `Description`.
    pub description: Option<String>,
    /// The authentication types, data operations and compute environments it supports.
    pub capabilities: Capabilities,
    /// The human-readable name of the type, as the catalog publishes it.
    pub display_name: Option<String>,
    /// The vendor id of the connector, or `None` where nothing states one.
    pub vendor: Option<String>,
    /// The categories the type belongs to, as the catalog's own category tokens.
    pub categories: Vec<String>,
    /// Where the service's own documentation describes what a connection of this type is
    /// configured with, or `None` for a connector the service neither maintains nor
    /// documents — one the source's own vendor publishes, or one an account registered.
    pub documentation_url: Option<String>,
}

/// Everything the service knows about `connection_type`, or `None` when it serves no such
/// connection type: the catalog entry recorded for that type, with the descriptors the way
/// it reaches its source carries.
pub fn describe_connection_type(connection_type: &str) -> Option<ConnectionTypeDetails> {
    let entry = connection_type_entry(connection_type)?;
    let family = entry.family;
    // What the connector itself publishes, over what every connector reached the same way
    // publishes: the catalog records one row per connector, so a read of one type answers
    // that connector's own descriptors wherever it records any.
    let profile = connector_profile(connection_type);
    let summary = entry.summary();
    // Whether the connector RETRIEVES the resources of its source is published for EVERY type
    // this read answers, with the value the catalog records for that type — the same capability,
    // from the same record, the LISTING's brief publishes for it ([`listed_capabilities`]), so
    // the two reads of one type cannot disagree about it and neither leaves a client to read it
    // false by omission.
    let capabilities = listed_capabilities(summary.capabilities, entry.supports_resource_retrieval);
    // The options the catalog LISTS for this type, in the order it lists them: the family's
    // own, with the connector's stated over them. The order is what a compute environment's
    // configuration publishes the position of each option from
    // ([`ConnectionFamily::compute_environment_configurations`]), so the list is carried as a
    // list and keyed only where the document reports a map.
    let listed_options = match profile {
        Some(profile) => profile.listed_connection_options(family.listed_connection_options()),
        None => family.listed_connection_options(),
    };
    // The form the ENTITY option's value takes is published naming the product whose entity it
    // is ([`naming_the_entity_of`]), so a client told a name is malformed is told which
    // source's entities it has to name.
    let listed_options = naming_the_entity_of(
        listed_options,
        connection_type_display_name(entry.connection_type),
    );
    // A connector the catalog CATALOGUES itself publishes that option as the entity of ITS OWN
    // product, named in the option's own account of the value. A connector published BY THE
    // PROTOCOL it speaks reads the entities the configuration of its requests names, which the
    // catalog describes as the data store's entity without naming a product — the same account a
    // type an account REGISTERED carries, nothing of whose registration names one
    // ([`naming_the_entity_of_the_product`]).
    let listed_options = if entry.rest_integration {
        listed_options
    } else {
        naming_the_entity_of_the_product(
            listed_options,
            connection_type_display_name(entry.connection_type),
        )
    };
    // A CONNECTOR publishes a FORM for that option where the names its source publishes its
    // entities under have one: its own row records either the pattern those names take, or that
    // the catalog publishes no form for the option at all — and a connector published BY THE
    // PROTOCOL it speaks publishes none unless its row records one, because what such a
    // connector reads are the entities its request configuration names one by one
    // ([`without_a_published_entity_form`]).
    let records_its_own_entity_form = profile.is_some_and(|profile| {
        profile
            .connection_options
            .iter()
            .any(|option| option.name == ENTITY_NAME_OPTION && option.validation.is_some())
    });
    let publishes_no_entity_form = profile.is_some_and(|profile| profile.publishes_no_entity_form);
    let listed_options =
        if publishes_no_entity_form || (entry.rest_integration && !records_its_own_entity_form) {
            without_a_published_entity_form(listed_options)
        } else {
            listed_options
        };
    let connection_options = property_map(listed_options.clone());
    // A connector published as a REST INTEGRATION publishes no configuration of a compute
    // environment's own driver: what reads it is the connector the service ships for the
    // protocol, configured with what a REST source's family publishes, so such a read answers
    // no per-environment configuration at all
    // ([`published_rest_connectors`]).
    let compute_environment_configurations = if entry.rest_integration {
        HashMap::new()
    } else {
        family.compute_environment_configurations(&capabilities, &listed_options, profile)
    };
    let mut authentication_configuration = authentication_configuration(
        entry.authentication_types,
        family,
        profile,
        connection_type_display_name(entry.connection_type),
        entry.rest_integration,
        entry.rest_integration,
    );
    // Such a connector's credentials are keyed by the key its provider issues the credential
    // under, which is published for the KIND of connector rather than per product, so a row
    // the catalog records no credential key of its own for publishes that key
    // ([`rest_connector_credential_descriptors`]) instead of the credential map itself. A
    // connector authorized through the provider's own authorization server is keyed by no such
    // key at all, so there is no credential map of that kind to publish for one.
    if entry.rest_integration
        && entry
            .authentication_types
            .contains(&AUTHENTICATION_TYPE_CUSTOM)
        && profile.is_none_or(|profile| profile.credentials.is_empty())
    {
        if let Some(configuration) = authentication_configuration.as_mut() {
            configuration.custom_authentication_properties = Some(at_credential_phase(
                rest_connector_credential_descriptors(),
            ));
        }
    }
    let shared_properties =
        family.connection_properties(takes_stored_credentials(entry.authentication_types));
    let connection_properties = match profile {
        Some(profile) => profile.published_connection_properties(shared_properties),
        None => shared_properties,
    };
    // A connector the catalog publishes BY THE PROTOCOL it speaks is reached by CALLING the
    // provider's API, so the base address those calls go to is a property of every create of such
    // a connection, whether or not the connector's own row records that address
    // ([`with_rest_connector_base_address`]).
    let mut connection_properties = if entry.rest_integration {
        with_rest_connector_base_address(connection_properties)
    } else {
        connection_properties
    };
    // A connector a FEDERATED CATALOG queries reaches the source, and the secret holding its
    // credentials, as a ROLE of the caller's account rather than as the caller — the federated
    // query runs in the catalog's own engine and not in the caller's session — so a type
    // published as federating names that role on its create, exactly as a connector reached by
    // REST requests does ([`ConnectionFamily::connection_properties`] publishes it for those).
    if capabilities.supports_catalog_federation == Some(true) {
        connection_properties
            .entry(ROLE_ARN_PROPERTY.to_string())
            .or_insert_with(role_arn_property);
    }
    let environment_properties = |environment: &str| {
        environment_connection_properties(
            &capabilities,
            &connection_properties,
            family,
            profile,
            connection_type,
            environment,
        )
    };
    Some(ConnectionTypeDetails {
        connection_type: summary.connection_type,
        description: summary.description,
        athena_connection_properties: environment_properties(COMPUTE_ENVIRONMENT_ATHENA),
        python_connection_properties: environment_properties(COMPUTE_ENVIRONMENT_PYTHON),
        spark_connection_properties: environment_properties(COMPUTE_ENVIRONMENT_SPARK),
        // A connector the service ships is published with the flags the catalog publishes for
        // it and no other, which are the ones its brief carries too
        // ([`reported_capabilities`]).
        capabilities,
        connection_properties: at_connection_creation(connection_properties),
        connection_options,
        authentication_configuration,
        compute_environment_configurations,
        physical_connection_requirements: family.physical_connection_requirements(),
        // A connector the service ships is reached by the driver it ships with, not by a
        // REST configuration an account registered for it. The authentication it takes is the
        // one the service publishes — and where the catalog publishes the connector as a REST
        // INTEGRATION, the declaration those descriptors are composed from is published beside
        // them, exactly as a read of a REGISTERED connector answers the one its registration
        // stated.
        rest_configuration: None,
        connector_authentication_configuration: entry.rest_integration.then(|| {
            published_rest_connector_authentication(entry.authentication_types, profile)
        }),
        display_name: summary.display_name,
        vendor: summary.vendor,
        categories: summary.categories,
        documentation_url: summary.documentation_url,
    })
}

/// The create properties the runtime named here addresses by keys of ITS OWN, under those
/// keys: the properties "specific to" that compute environment, which are the ones the
/// environment states for itself ([`EnvironmentProfile::connection_properties`]) and, where
/// the catalog records none, the ones it renames ([`ConnectionFamily::property_name_overrides`]).
/// `None` where that environment addresses every property by the key the create states it
/// under — a type that publishes no property of its own for an environment reports no map for
/// it rather than an empty one — and `None` for an environment the TYPE is not published as
/// usable from unless the CONNECTOR's own catalog records that environment's keys, which are
/// the driver's and not the runtime list's.
fn environment_connection_properties(
    capabilities: &Capabilities,
    connection_properties: &HashMap<String, Property>,
    family: ConnectionFamily,
    profile: Option<&ConnectorProfile>,
    connection_type: &str,
    environment: &str,
) -> Option<HashMap<String, Property>> {
    // The connector's own configuration of this environment, where the catalog records one:
    // the properties that environment's driver takes under keys of its own, which are no
    // rename of a create's key and so cannot be derived from one.
    let published = profile.and_then(|profile| profile.environment_profile(environment));
    if let Some(properties) = profile
        .zip(published)
        .and_then(|(profile, published)| profile.published_environment_properties(published))
    {
        return Some(properties);
    }
    // The engine running a FEDERATED QUERY hands the connector it queries a source through a
    // bucket to spill the rows a query cannot hold in memory to, and that spill is what the
    // connector takes under keys of its own: a type published as queryable through a federated
    // catalog is therefore configured with it wherever its own catalog records no configuration
    // of that environment, because the spill is the federated engine's and not the source's
    // ([`federated_query_spill_properties`]).
    if environment == COMPUTE_ENVIRONMENT_ATHENA
        && capabilities
            .supported_compute_environments
            .iter()
            .any(|supported| supported == COMPUTE_ENVIRONMENT_ATHENA)
    {
        return Some(federated_query_spill_properties(
            &connection_properties_section_url(connection_type),
        ));
    }
    // What a connection's properties are called in one environment is what the DRIVER that
    // environment loads calls them, which the catalog records per connector and per
    // environment — so a connector whose catalog records those keys publishes them whether or
    // not the TYPE is published as usable from that environment, exactly as the recorded
    // catalog does: a type published for the Spark runtime and a federated catalog alone still
    // reports what the Python shell's driver calls its properties, because the keys are the
    // driver's and the environment list says which runtimes a JOB may use the connection from.
    // Where the catalog records no keys of this connector's own, the ones its family renames
    // are published for the environments the type IS usable from and for no other.
    let records_its_own_keys = published
        .is_some_and(|published| !published.property_name_overrides.is_empty());
    if !records_its_own_keys
        && !capabilities
            .supported_compute_environments
            .iter()
            .any(|supported| supported == environment)
    {
        return None;
    }
    let renamed = environment_property_name_overrides(family, published, environment);
    let properties: HashMap<String, Property> = renamed
        .iter()
        .filter_map(|(property, key)| {
            let described = connection_properties.get(property)?;
            Some((
                key.clone(),
                created_with(Property {
                    name: key.clone(),
                    display_name: Some(display_label(key)),
                    ..described.clone()
                }),
            ))
        })
        .collect();
    (!properties.is_empty()).then_some(properties)
}

/// The keys an environment addresses a connection's create properties by, as the
/// configuration REPORTS them: keyed by the key the environment's own driver takes the value
/// under, each naming the create property it stands for, so a client holding the
/// environment's own key finds the property of the create it has to fill in.
fn reported_name_overrides(renamed: &HashMap<String, String>) -> HashMap<String, String> {
    renamed
        .iter()
        .map(|(property, key)| (key.clone(), property.clone()))
        .collect()
}

/// The keys the compute environment named here addresses a connection's CREATE PROPERTIES by:
/// the ones the CONNECTOR publishes for that environment where its catalog records any
/// (`published`, the row the caller resolved), and otherwise the ones every connector reached
/// the same way publishes ([`ConnectionFamily::property_name_overrides`]) — the same rule
/// every other descriptor of the document follows, the connector's own over its family's.
fn environment_property_name_overrides(
    family: ConnectionFamily,
    published: Option<&EnvironmentProfile>,
    environment: &str,
) -> HashMap<String, String> {
    match published.filter(|published| !published.property_name_overrides.is_empty()) {
        Some(published) => published.name_overrides(),
        None => family.property_name_overrides(environment),
    }
}

impl ConnectionTypeEntry {
    /// The capabilities of a connection of this type, as `DescribeConnectionType` and
    /// `ListConnectionTypes` both report them: every list and every flag is the value this
    /// type's own catalog row records, because the catalog publishes what a connector supports
    /// per connector and not per way of reaching a source.
    pub fn capabilities(&self) -> Capabilities {
        reported_capabilities(
            published_values(self.authentication_types),
            published_values(self.data_operations),
            published_values(self.compute_environments),
            self.capability_flags(),
        )
    }

    /// The capability flags this type is published with, as its own catalog row records them.
    pub fn capability_flags(&self) -> CapabilityFlags {
        CapabilityFlags {
            catalog_federation: self.supports_catalog_federation,
            custom_http_proxy: self.supports_custom_http_proxy,
            service_managed_authorization: self.supports_service_managed_authorization,
        }
    }

    /// What the service states about this type wherever it states it: its name, what a
    /// connection of it connects to, and what it supports — the summary a LISTING reports
    /// and a read of this one type is composed from.
    ///
    /// Every member is the catalog's own record of THIS type: the DISPLAY NAME is the product
    /// as the catalog publishes it ([`connection_type_display_name`]), the VENDOR is the id the
    /// connector is published under and the CATEGORIES the tokens the type is filed in, both
    /// off its own row, and the DOCUMENTATION ADDRESS is the one the catalog publishes for a
    /// type this service maintains the connector of ([`connection_type_documentation_url`]).
    pub fn summary(&self) -> ConnectionTypeSummary {
        ConnectionTypeSummary {
            connection_type: self.connection_type.to_string(),
            description: Some(self.published_description()),
            capabilities: self.capabilities(),
            display_name: Some(connection_type_display_name(self.connection_type).to_string()),
            vendor: self.vendor.map(ToString::to_string),
            categories: published_values(self.categories),
            documentation_url: connection_type_documentation_url(
                self.connection_type,
                self.vendor == Some(CONNECTOR_VENDOR_SELF),
            ),
        }
    }

    /// What the catalog publishes about the product a connection of this type reaches.
    ///
    /// The vendor's own published account of the product where the catalog records one for the
    /// type ([`connection_type_description`]), and otherwise the catalog's own entry line over
    /// the name the type is displayed under ([`catalog_entry_description`]) — the two forms the
    /// recorded catalog publishes, both keyed by the type and neither composed from the way its
    /// source is reached.
    fn published_description(&self) -> String {
        if let Some(published) = connection_type_description(self.connection_type) {
            return published.to_string();
        }
        catalog_entry_description(connection_type_display_name(self.connection_type))
    }
}

/// The published values of one catalog row's list member, as a reported document carries them.
fn published_values(values: &[&'static str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

impl ConnectionFamily {
    /// The data operations a job may run against a source of this family. A REST source is
    /// read; a store Glue has a driver for is read and written; a VPC path carries no data
    /// of its own, so neither.
    ///
    /// This is what the WAY of reaching a source allows, which is what the option descriptors
    /// of such a connection are scoped by and what a connector an account REGISTERED supports,
    /// its registration declaring no operation of its own. What the catalog PUBLISHES for a
    /// connector the service ships is that type's own recorded value instead
    /// ([`ConnectionTypeEntry::data_operations`]).
    pub fn supported_data_operations(self) -> Vec<String> {
        let operations: &[&str] = match self {
            Self::GenericJdbc
            | Self::Relational
            | Self::DocumentStore
            | Self::Stream
            | Self::FileTransfer
            | Self::AwsService
            | Self::Connector => &[DATA_OPERATION_READ, DATA_OPERATION_WRITE],
            Self::RestSource | Self::ViewValidationRedshift | Self::ViewValidationAthena => {
                &[DATA_OPERATION_READ]
            }
            Self::Network => &[],
        };
        operations.iter().map(|value| value.to_string()).collect()
    }

    /// The compute environments that can use a connection of this family: the Spark runtime
    /// wherever Glue has a driver for the source, the Python shell where the source is
    /// reached by a JDBC engine, and Athena where the source is queryable through a
    /// federated catalog.
    ///
    /// A source read through the VENDOR'S OWN REST API is reached by the connector Glue
    /// ships for it, and that connector is a Spark one: the Spark runtime is the only
    /// environment such a type is usable from, so neither a connector the service ships for
    /// a SaaS source nor a REST integration an account registered reports any other. An
    /// environment a type is not usable from is an environment a caller would configure a
    /// job it cannot run in, so the set reported is the one the type supports and nothing
    /// wider.
    ///
    /// This is what the WAY of reaching a source allows, which is what a connector an account
    /// REGISTERED is usable from, its registration declaring no environment of its own. What
    /// the catalog PUBLISHES for a connector the service ships is that type's own recorded
    /// value instead ([`ConnectionTypeEntry::compute_environments`]).
    pub fn supported_compute_environments(self) -> Vec<String> {
        let environments: &[&str] = match self {
            Self::Relational | Self::AwsService | Self::Connector => &[
                COMPUTE_ENVIRONMENT_SPARK,
                COMPUTE_ENVIRONMENT_PYTHON,
                COMPUTE_ENVIRONMENT_ATHENA,
            ],
            Self::GenericJdbc | Self::Network => {
                &[COMPUTE_ENVIRONMENT_SPARK, COMPUTE_ENVIRONMENT_PYTHON]
            }
            Self::DocumentStore | Self::Stream | Self::FileTransfer | Self::RestSource => {
                &[COMPUTE_ENVIRONMENT_SPARK]
            }
            Self::ViewValidationAthena => &[COMPUTE_ENVIRONMENT_ATHENA],
            // A Redshift view validation is run by Redshift itself, which is no Glue
            // compute environment.
            Self::ViewValidationRedshift => &[],
        };
        environments.iter().map(|value| value.to_string()).collect()
    }

    /// The properties a create of a connection of this family sets, keyed as the create
    /// keys them: by a value of the modelled `ConnectionPropertyKey` enum, which is the key
    /// of `ConnectionInput$ConnectionProperties`.
    ///
    /// `takes_stored_credentials` says whether the credentials the TYPE takes may be held
    /// in a Secrets Manager secret instead of on the connection, which is one more property
    /// of the create wherever that is so.
    pub fn connection_properties(self, takes_stored_credentials: bool) -> HashMap<String, Property> {
        let mut properties = match self {
            Self::GenericJdbc => vec![
                required_input(
                    "JDBC_CONNECTION_URL",
                    "The JDBC URL of the data store this connection reaches.",
                ),
                optional_input(
                    "JDBC_DRIVER_JAR_URI",
                    "The Amazon S3 location of the JDBC driver this connection loads.",
                ),
                optional_input(
                    "JDBC_DRIVER_CLASS_NAME",
                    "The class name of the JDBC driver this connection loads.",
                ),
                enforce_ssl_property(),
                optional_input(
                    "CUSTOM_JDBC_CERT",
                    "The Amazon S3 location of the certificate the data store presents.",
                ),
            ],
            Self::Relational => vec![
                required_input("HOST", "The host name of the database server."),
                required_input(PORT_PROPERTY, "The port the database server listens on."),
                optional_input("DATABASE", "The name of the database to connect to."),
                enforce_ssl_property(),
            ],
            Self::DocumentStore => vec![
                required_input(
                    "CONNECTION_URL",
                    "The URL of the document store this connection reaches.",
                ),
                optional_input("DATABASE", "The name of the database to connect to."),
                // The store, and the secret holding the connection's credentials, are reached
                // as a ROLE rather than as the caller — a property of the create for such a
                // store exactly as it is for a source reached by REST requests.
                role_arn_property(),
            ],
            Self::Stream => vec![
                required_input(
                    "KAFKA_BOOTSTRAP_SERVERS",
                    "The comma-separated host and port pairs of the stream's bootstrap servers.",
                ),
                allowing(
                    defaulting(
                        optional_input(
                            "KAFKA_SSL_ENABLED",
                            "Whether the connection to the bootstrap servers is encrypted.",
                        ),
                        "true",
                    ),
                    &["true", "false"],
                ),
                optional_input(
                    "KAFKA_CUSTOM_CERT",
                    "The Amazon S3 location of the certificate the bootstrap servers present.",
                ),
                optional_input(
                    "KAFKA_SASL_MECHANISM",
                    "The SASL mechanism the client authenticates to the stream with.",
                ),
            ],
            Self::FileTransfer => vec![
                required_input("HOST", "The host name of the file transfer endpoint."),
                defaulting(
                    optional_input(PORT_PROPERTY, "The port the file transfer endpoint listens on."),
                    "22",
                ),
            ],
            Self::AwsService => vec![
                optional_input(
                    "REGION",
                    "The Region the service is reached in, when it is not the Region the job \
                     runs in.",
                ),
                role_arn_property(),
            ],
            Self::Network => Vec::new(),
            Self::Connector => vec![
                required_input(
                    "CONNECTOR_URL",
                    "The location of the connector this connection loads.",
                ),
                allowing(
                    required_input(
                        "CONNECTOR_TYPE",
                        "The interface the connector implements.",
                    ),
                    &["JDBC", "SPARK", "MARKETPLACE_ATHENA", "CUSTOM_ATHENA"],
                ),
                required_input(
                    "CONNECTOR_CLASS_NAME",
                    "The entry-point class of the connector this connection loads.",
                ),
            ],
            Self::RestSource => vec![
                required_input(
                    "ENDPOINT",
                    "The base URL of the data source's API.",
                ),
                optional_input(
                    "ENDPOINT_TYPE",
                    "The kind of endpoint the base URL addresses.",
                ),
                optional_input(
                    "INSTANCE_ID",
                    "The tenant of the data source this connection reaches, where the source \
                     serves more than one.",
                ),
                // A connection reached by REST requests reaches the source, and the secret
                // holding its credentials, as a ROLE rather than as the caller — which is a
                // property of the create for every such type, a connector the service ships
                // included, exactly as it is for one an account registered
                // ([`RegisteredConnectionTypeEntry::connection_property_descriptors`]).
                role_arn_property(),
            ],
            Self::ViewValidationRedshift => vec![
                optional_input(
                    "CLUSTER_IDENTIFIER",
                    "The provisioned cluster that runs the view's SQL.",
                ),
                optional_input(
                    "WORKGROUP_NAME",
                    "The serverless workgroup that runs the view's SQL.",
                ),
                optional_input("DATABASE", "The database the view's SQL is run against."),
            ],
            Self::ViewValidationAthena => vec![
                optional_input(
                    "WORKGROUP_NAME",
                    "The workgroup that runs the view's SQL.",
                ),
                optional_input(
                    "REGION",
                    "The Region the workgroup is reached in, when it is not the Region the \
                     validation runs in.",
                ),
            ],
        };
        if takes_stored_credentials {
            properties.push(optional_input(
                "SECRET_ID",
                "The name or ARN of the Secrets Manager secret holding this connection's \
                 credentials.",
            ));
        }
        property_map(properties)
    }

    /// The options a Spark ETL script passes a data source of this family in the connection
    /// options map, which is what `ConnectionOptions` reports. These are the script's own
    /// keys, not the create's: the model keys them with no enum.
    pub fn connection_options(self) -> HashMap<String, Property> {
        property_map(self.listed_connection_options())
    }

    /// The same options, in the ORDER the catalog lists them rather than keyed by their names:
    /// the order a connector's own options are stated over ([`published_over`]) and the order
    /// the position each option is presented at follows
    /// ([`Self::compute_environment_configurations`]).
    pub fn listed_connection_options(self) -> Vec<Property> {
        let options = match self {
            Self::GenericJdbc | Self::Relational => vec![
                // The TABLE a job reads or writes, addressed as the DRIVER addresses it: within
                // a schema where the store has schemas, and in the store's own default schema
                // where the value names none — which is what the template the catalog publishes
                // for the value writes ([`JDBC_TABLE_OPTION_FORMAT`]).
                scoped(
                    written_as(
                        labelled(
                            required_input("dbtable", JDBC_TABLE_OPTION_DESCRIPTION),
                            JDBC_TABLE_OPTION_DISPLAY_NAME,
                        ),
                        JDBC_TABLE_OPTION_FORMAT,
                    ),
                    &[DATA_OPERATION_READ, DATA_OPERATION_WRITE],
                ),
                // RECORDED: the statement a READ of such a source runs is published as due of
                // that read, while the table a job may name instead is published as optional.
                // The two are not the same descriptor: the table is addressed for a write as
                // well, and a read of it is a statement the driver composes, which is why the
                // catalog records the statement as the option that read carries and the table
                // as one it may carry.
                scoped(
                    required_input("query", "The query whose result set is read."),
                    &[DATA_OPERATION_READ],
                ),
            ],
            Self::DocumentStore => vec![
                scoped(
                    required_input("database", "The database a job reads or writes."),
                    &[DATA_OPERATION_READ, DATA_OPERATION_WRITE],
                ),
                scoped(
                    required_input("collection", "The collection a job reads or writes."),
                    &[DATA_OPERATION_READ, DATA_OPERATION_WRITE],
                ),
                // How a READ of the collection is split across the cluster, which is the
                // driver's own setting and so is scoped to the read alone: the partitioners
                // the store's own driver ships, the one it splits with when a job names none,
                // the field it splits on and the size of each partition it reads.
                scoped(
                    defaulting(
                        allowing(
                            optional_input(
                                "partitioner",
                                "The partitioner a read splits the collection across the \
                                 cluster with.",
                            ),
                            DOCUMENT_STORE_PARTITIONERS,
                        ),
                        DOCUMENT_STORE_DEFAULT_PARTITIONER,
                    ),
                    &[DATA_OPERATION_READ],
                ),
                scoped(
                    optional_input(
                        "partitionerOptions.partitionKey",
                        "The field the partitioner splits the collection on.",
                    ),
                    &[DATA_OPERATION_READ],
                ),
                scoped(
                    sized_in_whole_megabytes(optional_input(
                        "partitionerOptions.partitionSizeMB",
                        "The size in megabytes of each partition the collection is read in.",
                    )),
                    &[DATA_OPERATION_READ],
                ),
            ],
            Self::Stream => vec![
                required_input("topicName", "The topic to read or write."),
                allowing(
                    defaulting(
                        optional_input(
                            "startingOffsets",
                            "Where in the topic a read starts.",
                        ),
                        "latest",
                    ),
                    &["earliest", "latest"],
                ),
            ],
            Self::FileTransfer => vec![required_input(
                "path",
                "The path on the endpoint that is read or written.",
            )],
            Self::AwsService | Self::RestSource => vec![
                // The entity a job works on is addressed by the name the source's own API gives
                // it, and such a name has a FORM — so the option is published with the pattern a
                // client matches the value against, exactly as a connector naming the entity of
                // its own product publishes it ([`in_entity_name_form`]).
                in_entity_name_form(scoped(
                    required_input(ENTITY_NAME_OPTION, ENTITY_NAME_DESCRIPTION),
                    &self
                        .supported_data_operations()
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<&str>>(),
                )),
                // The version of the provider's API is published with the operations it applies
                // to by the CONNECTOR that records the versions it reads through ([`api_version`]);
                // a type whose row records none publishes the shared descriptor alone.
                optional_input(
                    "API_VERSION",
                    "The version of the data source's API the entity is read through.",
                ),
                scoped(
                    optional_input(
                        "SELECTED_FIELDS",
                        "The fields of the entity that are read.",
                    ),
                    &[DATA_OPERATION_READ],
                ),
                scoped(
                    optional_input(
                        "FILTER_PREDICATE",
                        "The predicate rows are filtered by before they are read.",
                    ),
                    &[DATA_OPERATION_READ],
                ),
            ],
            Self::Connector => vec![required_input(
                "className",
                "The class of the connector the source is read and written through.",
            )],
            Self::Network | Self::ViewValidationRedshift | Self::ViewValidationAthena => {
                Vec::new()
            }
        };
        options
    }

    /// One configuration per compute environment the family supports, each carrying that
    /// environment's own options and the keys that environment addresses the type's create
    /// properties by ([`Self::property_name_overrides`]) — the empty map where an environment
    /// renames nothing, because an empty override is what "nothing is renamed in this
    /// environment" says.
    ///
    /// `profile` is the CONNECTOR's own catalog, where the service records one: the options a
    /// runtime's driver takes, the keys it addresses the create's properties by and the create
    /// properties it takes under no key at all are published per connector AND per environment
    /// ([`EnvironmentProfile`]), so two connectors reached the same way are configured in one
    /// runtime by their own drivers rather than by one shared descriptor.
    pub fn compute_environment_configurations(
        self,
        capabilities: &Capabilities,
        listed_options: &[Property],
        profile: Option<&ConnectorProfile>,
    ) -> HashMap<String, ComputeEnvironmentConfiguration> {
        capabilities
            .supported_compute_environments
            .iter()
            .map(|environment| {
                let published = profile
                    .and_then(|profile| profile.environment_profile(environment));
                let options = match profile.zip(published) {
                    Some((profile, published)) => profile
                        .published_environment_options(published, listed_options.to_vec()),
                    None => listed_options.to_vec(),
                };
                (
                    environment.clone(),
                    ComputeEnvironmentConfiguration {
                        // The NAME of a configuration is the environment as the catalog
                        // publishes it — the runtime's own name as a word, which is the label
                        // of the modelled value it is keyed by ([`display_label`]) — and not
                        // that value as the enum spells it, exactly as the label of a property
                        // is the label of its key rather than the key.
                        name: display_label(environment),
                        description: compute_environment_description(environment).to_string(),
                        compute_environment: environment.clone(),
                        supported_authentication_types: published_authentication_order(
                            match published {
                                // The authentication a connection reached from one environment is
                                // created with is recorded per connector and per environment: a
                                // driver that reaches the source one way alone admits the one type
                                // that way takes ([`EnvironmentProfile::supported_authentication_types`]).
                                Some(published) => published.reported_authentication_types(
                                    &capabilities.supported_authentication_types,
                                ),
                                None => capabilities.supported_authentication_types.clone(),
                            },
                        ),
                        connection_options: at_published_positions(options),
                        connection_property_name_overrides: reported_name_overrides(
                            &environment_property_name_overrides(self, published, environment),
                        ),
                        connection_option_name_overrides: reported_name_overrides(
                            &published
                                .map(EnvironmentProfile::option_name_overrides)
                                .unwrap_or_default(),
                        ),
                        connection_properties_required_overrides: Vec::new(),
                        physical_connection_properties_required: Some(
                            self.physical_placement_required()
                                || environment == COMPUTE_ENVIRONMENT_ATHENA,
                        ),
                        // The create properties this environment's own driver addresses under
                        // no key of its own, where the connector's catalog records any.
                        connection_property_exclusions: published
                            .and_then(EnvironmentProfile::exclusions),
                        __type: Some(COMPUTE_ENVIRONMENT_CONFIGURATION_TYPE_TAG.to_string()),
                    },
                )
            })
            .collect()
    }

    /// The keys the compute environment named here addresses a connection of this family's
    /// CREATE PROPERTIES by, where they are not the keys the create states them under.
    ///
    /// A runtime reaches the source through the DRIVER the way of reaching that source calls
    /// for, and a driver names its own settings: the Spark runtime hands a document store's
    /// driver the store's address and a JDBC driver its encryption setting under the keys
    /// those drivers define, so the configuration states that key beside the create's. Which
    /// settings are renamed therefore follows the way the source is reached and not the
    /// individual product, and an environment that renames nothing states an empty map.
    pub fn property_name_overrides(self, environment: &str) -> HashMap<String, String> {
        if environment != COMPUTE_ENVIRONMENT_SPARK {
            return HashMap::new();
        }
        let renamed: &[(&str, &str)] = match self {
            Self::DocumentStore => DOCUMENT_STORE_DRIVER_KEYS,
            Self::GenericJdbc | Self::Relational => &[(ENFORCE_SSL_PROPERTY, "ssl")],
            _ => &[],
        };
        renamed
            .iter()
            .map(|(property, key)| ((*property).to_string(), (*key).to_string()))
            .collect()
    }

    /// Whether a connection of this family reaches its source by REST requests the connector
    /// itself writes, which is what makes WHERE a property sits in such a request, and the
    /// key it is sent under there, something the catalog states about it at all (the modelled
    /// `PropertyLocation`: "where this property should be included in REST requests").
    pub fn reached_by_rest_requests(self) -> bool {
        matches!(self, Self::RestSource)
    }

    /// Whether a create of this family MUST state where in a VPC the connection sits. A VPC
    /// path is nothing BUT its placement, where a source that can also be reached over the
    /// public API of its own endpoint leaves it optional.
    ///
    /// This is what the FAMILY requires of every create of such a connection. ONE compute
    /// environment requires the placement whatever the family states: the connector a
    /// FEDERATED QUERY reaches the source through runs inside the network the source is
    /// reached in, so that environment's own configuration publishes the placement as required
    /// ([`Self::compute_environment_configurations`]).
    fn physical_placement_required(self) -> bool {
        matches!(self, Self::Network)
    }

    /// Where in a VPC a connection of this family sits, keyed by the members of the modelled
    /// `PhysicalConnectionRequirements` structure — the placement every connection may state,
    /// required only where the connection is nothing but that placement
    /// ([`Self::physical_placement_required`]).
    pub fn physical_connection_requirements(self) -> HashMap<String, Property> {
        let required = self.physical_placement_required();
        let describe = |name: &str| {
            let placement = if required {
                required_input(name, name)
            } else {
                optional_input(name, name)
            };
            // The catalog publishes no label of its own for a placement: what the value is,
            // is the member of the modelled `PhysicalConnectionRequirements` structure it is
            // keyed by, so the label is that member's own name.
            labelled(placement, name)
        };
        // What each placement IS, as the catalog publishes it: the member of
        // `PhysicalConnectionRequirements` the placement is keyed by, which is the whole of
        // what the catalog states about it — the placements are the one part of the document
        // the catalog describes by naming, so the description is that name and not a sentence
        // composed about it.
        property_map(vec![
            describe("SubnetId"),
            describe("SecurityGroupIdList"),
            describe("AvailabilityZone"),
        ])
    }
}

/// The partitioners the driver of a DOCUMENT STORE ships, which are the values its `partitioner`
/// option admits: the one it splits a read with by default, the ones that sample, page or split
/// a collection by the store's own vector, and the one that reads a sharded collection shard by
/// shard.
///
/// RECORDED catalog data, as the per-connector rows are: the option's values are the driver's own
/// class names, published by the catalog for the stores that driver reads
/// (`ConnectionFamily::DocumentStore`).
const DOCUMENT_STORE_PARTITIONERS: &[&str] = &[
    DOCUMENT_STORE_DEFAULT_PARTITIONER,
    "MongoSamplePartitioner",
    "MongoShardedPartitioner",
    "MongoSplitVectorPartitioner",
    "MongoPaginateByCountPartitioner",
    "MongoPaginateBySizePartitioner",
];

/// The partitioner such a driver splits a read with when a job names none; see
/// [`DOCUMENT_STORE_PARTITIONERS`].
const DOCUMENT_STORE_DEFAULT_PARTITIONER: &str = "MongoDefaultPartitioner";

/// The same option, whose value is a size in WHOLE MEGABYTES: the form such a value is written
/// in, published as the pattern a client matches the value against before sending it.
fn sized_in_whole_megabytes(mut property: Property) -> Property {
    property.validations = Some(vec![regex_validation(
        WHOLE_MEGABYTES_PATTERN,
        WHOLE_MEGABYTES_VALIDATION,
    )]);
    property
}

/// The same option, whose value is the NAME of an entity of the source's own API: the form such
/// a name is written in, published as the pattern a client matches the value against before
/// sending it. One form, wherever the document publishes that option — a connector naming the
/// entity of its own product publishes the same one ([`entity_name`]), so the two cannot state
/// different forms for one value.
fn in_entity_name_form(mut option: Property) -> Property {
    option.validations = Some(vec![regex_validation(
        ENTITY_NAME_PATTERN,
        ENTITY_NAME_VALIDATION,
    )]);
    option
}

/// These options, with the ENTITY option's published form described by NAMING the product whose
/// entity the value is: what the catalog publishes about that value is an entity of THAT source,
/// so the sentence stating what its form requires names the connector the entities belong to
/// rather than describing an entity name in general.
///
/// A connector whose own row records what the form of its entity names requires keeps that
/// account ([`ConnectorProfile::connection_options`]): only the sentence every entity option
/// shares ([`ENTITY_NAME_VALIDATION`]) is the one this names the product in.
fn naming_the_entity_of(mut options: Vec<Property>, connector: &str) -> Vec<Property> {
    for option in &mut options {
        if option.name != ENTITY_NAME_OPTION {
            continue;
        }
        for validation in option.validations.iter_mut().flatten() {
            if validation.description.as_deref() == Some(ENTITY_NAME_VALIDATION) {
                validation.description = Some(entity_name_validation(connector));
            }
        }
    }
    options
}

/// These options, with the ENTITY option published as the entity of THIS product: what a job
/// names is one of the entities that one source holds, so the option's own account of the value
/// names the product it is an entity of rather than stating that it is a data store's.
///
/// A connector whose own row records an account of the option keeps it
/// ([`ConnectorProfile::connection_options`]): only the account every entity option shares
/// ([`ENTITY_NAME_DESCRIPTION`]) is the one this names the product in.
fn naming_the_entity_of_the_product(mut options: Vec<Property>, connector: &str) -> Vec<Property> {
    for option in &mut options {
        if option.name == ENTITY_NAME_OPTION && option.description == ENTITY_NAME_DESCRIPTION {
            option.description = entity_name_description(connector);
        }
    }
    options
}

/// What the entity option IS, as the catalog publishes it for the connector whose entities the
/// value is one of: an entity of THAT source, picked from the ones it holds.
fn entity_name_description(connector: &str) -> String {
    format!("Select your {connector} entity.")
}

/// What the form of an entity name requires of the value, as the catalog publishes it for the
/// connector whose entities it names: a name that source itself publishes an entity under.
fn entity_name_validation(connector: &str) -> String {
    format!("Entity name must be a valid {connector} entity.")
}

/// These options, with no published FORM on the ENTITY option: the option says what the value is
/// and states nothing about how it is written.
///
/// The catalog publishes no form for that option on a connector whose own row records that it
/// publishes none ([`ConnectorProfile::publishes_no_entity_form`]), on a connector published
/// BY THE PROTOCOL it speaks, whose entities are the ones the configuration of its requests names
/// one by one rather than whatever a shared pattern matches, and on a type an ACCOUNT REGISTERED,
/// whose registration states the entities its requests reach and no pattern their names take —
/// while a connector whose row records a form keeps it
/// ([`ConnectorProfile::connection_options`], read before this is applied).
pub(super) fn without_a_published_entity_form(mut options: Vec<Property>) -> Vec<Property> {
    for option in &mut options {
        if option.name == ENTITY_NAME_OPTION {
            // The option is still published WITH its validation list, as every property of this
            // document is: what such a connector publishes is a list holding no check, not the
            // absence of the member.
            option.validations = Some(Vec::new());
        }
    }
    options
}

/// The form a size published in whole megabytes is written in: a count of megabytes, which is a
/// whole number of at least one.
const WHOLE_MEGABYTES_PATTERN: &str = r"^[1-9]\d*$";

/// What that form requires of the value.
const WHOLE_MEGABYTES_VALIDATION: &str = "Entry must be a whole number of megabytes";

/// A data store a job reads and writes through a driver of this service's own.
const CATEGORY_DATABASE: &str = "DATABASE";
/// A record stream.
const CATEGORY_STREAM: &str = "STREAM";
/// An endpoint files are transferred from and to.
const CATEGORY_FILE_TRANSFER: &str = "FILE_TRANSFER";
/// A service of this cloud.
const CATEGORY_AWS: &str = "AWS";
/// A path into a VPC, which carries no data source of its own.
const CATEGORY_NETWORK: &str = "NETWORK";
/// A connector the customer supplies or subscribes to.
const CATEGORY_CONNECTOR: &str = "CUSTOM";
/// An application read through the vendor's own API: the one category token a recorded
/// listing shows, which is why every other is written in that same token form.
const CATEGORY_SAAS: &str = "SAAS";
/// An engine a catalog view's SQL is validated against.
const CATEGORY_VIEW_VALIDATION: &str = "VIEW_VALIDATION";

/// The published logo ASSET of `connection_type`: the asset named after the type where the
/// catalog publishes one of its own for it, and the shared default asset where it does not
/// ([`has_own_logo_asset`]).
///
/// Which of the two a type resolves to is catalog data, so a client that keys on the shared
/// default asset to detect "this type has no logo of its own" can tell the two cases apart.
#[must_use]
pub fn connection_type_logo_asset(connection_type: &str) -> String {
    if has_own_logo_asset(connection_type) {
        format!("{connection_type}{CONNECTION_TYPE_LOGO_SUFFIX}")
    } else {
        format!("{DEFAULT_LOGO_ASSET}{CONNECTION_TYPE_LOGO_SUFFIX}")
    }
}

/// Where the logo of `connection_type` is published, as both reads of a connection type
/// report it (`ConnectionTypeBrief$LogoUrl`, "the URL of the logo associated with a
/// connection type"): the address of that type's published asset
/// ([`connection_type_logo_asset`]) on the endpoint this emulator serves, so a client that
/// renders a connection-type tile is led back here and never to a host outside it.
///
/// `endpoint` is the base address of this emulator (`ctx.endpoint()`); the rest of the
/// address is the published asset, so the logo of a type is at the same address on every read
/// and every type with no logo of its own resolves to the one shared asset.
#[must_use]
pub fn connection_type_logo_url(endpoint: &str, connection_type: &str) -> String {
    format!(
        "{}/{CONNECTION_TYPE_LOGO_PREFIX}/{}",
        endpoint.trim_end_matches('/'),
        connection_type_logo_asset(connection_type)
    )
}

/// The segment of a published logo address that says what the address is OF.
const CONNECTION_TYPE_LOGO_PREFIX: &str = "connection-types";

/// The asset every connection type the catalog publishes no logo of its own for resolves to:
/// the catalog's ONE shared default logo, named for what it is.
const DEFAULT_LOGO_ASSET: &str = "DEFAULTLOGO";

/// What a published logo asset is named with: the image format the catalog publishes its
/// logos in.
const CONNECTION_TYPE_LOGO_SUFFIX: &str = ".svg";

/// Whether credentials of one of these authentication types may be held in a Secrets
/// Manager secret: the two credential kinds the model documents a `SecretArn` as an
/// alternative to ("for supplying basic auth credentials when NOT providing a `SecretArn`
/// value" — `BasicAuthenticationCredentials`), and the OAuth2 credentials stored the same
/// way. A connection type authenticated by IAM alone holds no credential to store.
pub fn takes_stored_credentials(authentication_types: &[&str]) -> bool {
    authentication_types.iter().any(|kind| {
        [
            AUTHENTICATION_TYPE_BASIC,
            AUTHENTICATION_TYPE_OAUTH2,
            AUTHENTICATION_TYPE_CUSTOM,
        ]
        .contains(kind)
    })
}

/// How a connection that supports these authentication types supplies its credentials,
/// keyed by the members of the modelled `AuthenticationConfigurationInput` and the
/// structures beneath it, or `None` for a type that takes no credentials at all.
///
/// The descriptors reported are exactly the ones the supported types call for: the
/// authentication type itself admits those types and nothing else, and each kind's own
/// properties are reported only where that kind is one of them.
///
/// `profile` is the CONNECTOR's own catalog, where the service records one: the provider's
/// own authorization and token endpoints and the keys its credential map is keyed by are
/// published per connector, so two connectors reached the same way are reached through their
/// own providers rather than through one shared descriptor.
///
/// `connector` is the name the catalog publishes the connector under, which the descriptors of
/// the client application the CALLER registered with that provider name: what such a
/// descriptor states is the application the caller built with THAT provider
/// ([`user_managed_client_id_description`]).
///
/// `published_by_protocol` is whether the catalog publishes this connector BY THE PROTOCOL it
/// speaks ([`ConnectionTypeEntry::rest_integration`]) rather than under a vendor id of its own,
/// which is what decides the label and the form of the stored secret
/// ([`secret_arn_property`]).
///
/// `credentials_spelled_as_written` is whether the halves of an account's own credential are
/// published under the key a create states them under SPELLED AS THAT KEY IS WRITTEN rather than
/// under the label composed from it ([`display_label`]): the catalog spells them that way for a
/// connector it publishes by the protocol it speaks, while every descriptor of a type an ACCOUNT
/// REGISTERED is published under the label of the name it was declared with — the registration is
/// what such a read answers, and nothing of it spells a label of its own.
pub fn authentication_configuration(
    authentication_types: &[&str],
    family: ConnectionFamily,
    profile: Option<&ConnectorProfile>,
    connector: &str,
    published_by_protocol: bool,
    credentials_spelled_as_written: bool,
) -> Option<AuthConfiguration> {
    if authentication_types.is_empty() {
        return None;
    }
    let supports = |kind: &str| authentication_types.contains(&kind);

    // The authentication type's own descriptor is the one the service publishes for every
    // connection type, and each type it admits describes itself under the modelled
    // `AllowedValue$Description`.
    let mut authentication_type =
        required_input("AuthenticationType", AUTHENTICATION_TYPE_DESCRIPTION);

    authentication_type.allowed_values = Some(
        authentication_types
            .iter()
            .map(|kind| {
                let mut admitted =
                    allowed_value(kind, Some(authentication_type_description(kind, profile)));
                // The label an admitted mechanism is published under is the connector's own
                // where its row records one ([`ConnectorProfile::authentication_type_label`]):
                // a provider that authenticates an account by a mechanism of its own names
                // that mechanism, while the value a create states stays the modelled one.
                if let Some(published) =
                    profile.and_then(|profile| profile.authentication_type_label(kind))
                {
                    admitted.display_name = Some(published.to_string());
                }
                admitted
            })
            .collect(),
    );
    // A type the catalog publishes exactly ONE authentication type for is created with THAT
    // type: a create has nothing to choose between, so the one published type is the value the
    // property takes when a create states none. A type published with a CHOICE of several
    // publishes no default, because which of them a connection is created with is the caller's
    // to state.
    if let [published] = authentication_types {
        authentication_type.default_value = Some((*published).to_string());
    }

    Some(AuthConfiguration {
        authentication_type: supplied_at_credential_phase(authentication_type),
        secret_arn: takes_stored_credentials(authentication_types)
            .then(|| secret_arn_property(profile, published_by_protocol)),
        o_auth2_properties: supports(AUTHENTICATION_TYPE_OAUTH2)
            .then(|| at_credential_phase(oauth2_properties(profile, connector))),
        basic_authentication_properties: supports(AUTHENTICATION_TYPE_BASIC).then(|| {
            at_credential_phase(basic_authentication_properties(
                family,
                profile,
                credentials_spelled_as_written,
            ))
        }),
        custom_authentication_properties: supports(AUTHENTICATION_TYPE_CUSTOM)
            .then(|| at_credential_phase(custom_authentication_properties(profile))),
        __type: Some(AUTH_CONFIGURATION_TYPE_TAG.to_string()),
    })
}

/// The descriptor of the Secrets Manager secret a connection's credentials may be held in
/// instead of on the connection itself: the one property of the configuration whose value
/// has a FORM, so it is the one that carries a validation, published at the position the
/// catalog presents it at within the authentication configuration
/// ([`SECRET_ARN_ORDER`]).
///
/// `profile` is the CONNECTOR's own catalog: whether a create of this type NAMES the secret
/// ([`ConnectorProfile::secret_required`]), the label the secret is published under
/// ([`ConnectorProfile::secret_display_name`]) and the form its value is matched against
/// ([`ConnectorProfile::secret_form`]) are each recorded per connector, exactly as every other
/// published descriptor of a connector is — nothing about this property follows from the
/// authentication types the type admits or from the way its source is reached, so a row
/// recording any of the three is published with what it records.
///
/// `published_by_protocol` is whether the catalog publishes the type BY THE PROTOCOL its connector
/// speaks, which is what decides the label and the form of a row that records neither: the catalog
/// publishes the secret of such a connector under the shorter of the two labels it records for this
/// property ([`REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME`]) and with the partitions that kind of
/// connector's own form names ([`REST_CONNECTOR_SECRET_ARN_PATTERN`]).
fn secret_arn_property(
    profile: Option<&ConnectorProfile>,
    published_by_protocol: bool,
) -> Property {
    let stated = property(
        "SecretArn",
        SECRET_ARN_DESCRIPTION,
        profile.is_some_and(|profile| profile.secret_required),
        PROPERTY_TYPE_USER_INPUT,
    );
    let label = profile
        .and_then(|profile| profile.secret_display_name)
        .unwrap_or(if published_by_protocol {
            REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME
        } else {
            SECRET_ARN_DISPLAY_NAME
        });
    let mut property = supplied_at_credential_phase(labelled(stated, label));
    // The pattern the value is matched against and the sentence stating what that pattern
    // requires are ONE record per kind of connector, because the catalog publishes them
    // together: the recorded answer of a connector published by the protocol it speaks carries
    // the pair of [`REST_CONNECTOR_SECRET_ARN_FORM`] and the recorded answer of one the catalog
    // catalogues itself the pair of [`CATALOGUED_CONNECTOR_SECRET_ARN_FORM`], so neither half of
    // a pair is read off the other half of the other.
    let form = profile
        .and_then(|profile| profile.secret_form)
        .unwrap_or(if published_by_protocol {
            REST_CONNECTOR_SECRET_ARN_FORM
        } else {
            CATALOGUED_CONNECTOR_SECRET_ARN_FORM
        });
    property.validations = Some(vec![regex_validation(form.pattern, form.description)]);
    ordered(property, SECRET_ARN_ORDER)
}

/// The validation the catalog publishes for a value that has a FORM: the kind of check it is,
/// the pattern the value is matched against, and what that pattern requires of the value.
/// Every published form of this document is built here, so a client compiles the same kind of
/// check whichever property it came from.
#[must_use]
pub fn regex_validation(pattern: &str, description: &str) -> Validation {
    Validation {
        validation_type: Some(VALIDATION_TYPE_REGEX.to_string()),
        patterns: Some(vec![pattern.to_string()]),
        description: Some(description.to_string()),
    }
}

/// What the `SecretArn` property IS, as the catalog publishes the descriptor: the secret of
/// this cloud the credentials are chosen from, and why a caller would rather name one than
/// write the credentials onto the connection.
const SECRET_ARN_DESCRIPTION: &str = "Choose a secret from AWS Secrets Manager. AWS secrets \
                                      eliminate hardcoding sensitive information.";

/// The label of the `SecretArn` property: what the caller PICKS — a secret of this cloud,
/// addressed by its ARN, which is the form the value takes ([`SECRET_ARN_PATTERN`]) — as the
/// catalog publishes it for a connector it catalogues itself.
const SECRET_ARN_DISPLAY_NAME: &str = "AWS Secret Manager ARN";

/// The label the catalog publishes the same property under for a connector reached by calling
/// the provider's own API with the key that provider issues: the thing chosen, named without
/// the shape of its identifier. The label is published per connector, so one of the two is the
/// answer for a given type and neither is composed from the key's own words.
const REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME: &str = "AWS Secret";

/// The position the catalog presents the stored secret at within the authentication
/// configuration: after the authentication type a connection is created with and the
/// credentials that type calls for.
const SECRET_ARN_ORDER: i32 = 3;

/// What the validation of the ROLE a connection is reached as requires of the value: an IAM
/// ARN, which is the form the catalog publishes for the one property of this document whose
/// value names a resource of that service ([`role_arn_property`]).
const ARN_VALIDATION_DESCRIPTION: &str = "Entry must be in IAM ARN format";

/// What the validation of the STORED SECRET requires of the value, as the catalog states it for a
/// connector it CATALOGUES itself: the ARN of a Secrets Manager secret, named after the service
/// that holds it, which is what the pattern published beside it admits
/// ([`CATALOGUED_CONNECTOR_SECRET_ARN_FORM`]). A connector published by the protocol it speaks
/// states the sentence its own kind records ([`REST_CONNECTOR_SECRET_ARN_FORM`]), and a row
/// recording the form of its own states that over either ([`ConnectorProfile::secret_form`]).
pub(super) const SECRETS_MANAGER_ARN_VALIDATION: &str =
    "Entry must be in SecretsManager ARN format";

/// The pattern the catalog publishes for the `SecretArn` of a connector it CATALOGUES: the ARN
/// of a Secrets Manager secret in any partition that form names — the commercial one, China,
/// GovCloud and the sovereign partition — whose region and account fields may be empty or
/// stated, and whose resource field is the secret's name followed by whatever stage or version
/// the caller addressed.
const SECRET_ARN_PATTERN: &str = r"^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc):secretsmanager:[\w\d-]*:\d{0,12}:secret:[\w\d-]*\/?[\w\d-]*)(\/.*)?.*$";

/// The pattern it publishes for the same property on a connector published BY THE PROTOCOL it
/// speaks: the same form over one partition more, the isolated one. RECORDED per kind, like the
/// label is ([`REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME`]) — the recorded answer for a connector the
/// catalog publishes as a REST integration carries that partition and the short label, and the
/// recorded answer for a connector the catalog catalogues itself carries neither — so neither
/// form is composed from the other and a connector is published the one its own kind records.
const REST_CONNECTOR_SECRET_ARN_PATTERN: &str = r"^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc|aws-iso-e):secretsmanager:[\w\d-]*:\d{0,12}:secret:[\w\d-]*\/?[\w\d-]*)(\/.*)?.*$";

/// The form the catalog publishes for the stored secret of a connector published BY THE PROTOCOL
/// it speaks: the pattern that kind of connector's form names, with the sentence published beside
/// it — the one the catalog states of every ARN-valued property of such a document
/// ([`ARN_VALIDATION_DESCRIPTION`]). RECORDED as the PAIR it is published as, like the label of
/// the same property is ([`REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME`]).
const REST_CONNECTOR_SECRET_ARN_FORM: PublishedForm = PublishedForm {
    pattern: REST_CONNECTOR_SECRET_ARN_PATTERN,
    description: ARN_VALIDATION_DESCRIPTION,
};

/// The form it publishes for the same property on a connector it CATALOGUES itself: that kind's
/// own pattern, with what the pattern requires of the value stated as the ARN of a secret of the
/// service that holds secrets ([`SECRETS_MANAGER_ARN_VALIDATION`]). See
/// [`REST_CONNECTOR_SECRET_ARN_FORM`] for why each kind's pair is recorded whole.
const CATALOGUED_CONNECTOR_SECRET_ARN_FORM: PublishedForm = PublishedForm {
    pattern: SECRET_ARN_PATTERN,
    description: SECRETS_MANAGER_ARN_VALIDATION,
};

/// The pattern the catalog publishes for a role: the ARN of an IAM resource of the account, in
/// the partitions that property's own form names — the four the secret's form names and the
/// isolated partition beside them — whose region and account fields may be empty or stated,
/// followed by the resource type and the path and name the resource was created under, so a
/// role carrying a path or a stated region field is admitted rather than refused.
const ROLE_ARN_PATTERN: &str =
    r"^(arn:(?:aws|aws-cn|aws-us-gov|aws-eusc|aws-iso-e):iam:[\w\d-]*:\d{0,12}:[\w\d-]*\/?[\w\d-]*)(\/.*)?.*$";

/// What the `AuthenticationType` property of a connection type IS, as the service publishes
/// the descriptor: one sentence, the same for every connection type, because the property is
/// the same property — which type of authentication a connection of it is created with.
const AUTHENTICATION_TYPE_DESCRIPTION: &str = "Authentication type to connect to data source.";

/// How one admitted authentication type describes itself in the `AllowedValues` of the
/// `AuthenticationType` property: what the value IS — authentication of that kind — spelled as
/// the VALUE itself is written, which is also the label such a value is published under
/// ([`allowed_value`]). One mechanism is named one way wherever this document names it, so the
/// account of a value the model adds later reads the same way as the accounts of the values it
/// is added beside.
///
/// A CONNECTOR whose own entry records an account of a mechanism publishes that account
/// ([`ConnectorProfile::authentication_type_description`]) — the credential its provider
/// issues names the mechanism, and the provider's own wording of a mechanism is the
/// connector's to publish.
fn authentication_type_description(kind: &str, profile: Option<&ConnectorProfile>) -> String {
    if let Some(published) =
        profile.and_then(|profile| profile.authentication_type_description(kind))
    {
        return published.to_string();
    }
    format!("{kind} Authentication")
}

/// What the compute environment named here is, as its configuration describes it.
fn compute_environment_description(environment: &str) -> &'static str {
    match environment {
        COMPUTE_ENVIRONMENT_SPARK => {
            "The Glue Spark runtime, which reads and writes this connection's data source from a \
             Spark ETL job."
        }
        COMPUTE_ENVIRONMENT_PYTHON => {
            "The Glue Python shell runtime, which reads and writes this connection's data source \
             from a Python script."
        }
        COMPUTE_ENVIRONMENT_ATHENA => {
            // RECORDED: the catalog publishes the federated catalog's own environment as the
            // DATA INTERFACE it configures — the vocabulary the model itself names a compute
            // environment in ("data interface types (compute environments)",
            // `DescribeConnectionTypeResponse$Capabilities`) — rather than as a sentence about
            // what that runtime does with the source.
            "Athena data interface configuration"
        }
        // Every value here comes from a family's own list, so no other environment can
        // reach this; a value the model adds later is described as nothing in particular
        // rather than as one of the three above.
        _ => "A compute environment that reads and writes this connection's data source.",
    }
}

/// The OAuth2 configuration of a connection type that authenticates that way, keyed by the
/// members of the modelled `OAuth2PropertiesInput`, `OAuth2ClientApplication`,
/// `AuthorizationCodeProperties` and `OAuth2Credentials` — the properties a create of an
/// OAuth2 connection sets — beside the two the service itself supplies for the
/// authorization-code leg: the URL the user is sent to, and the scope the access token is
/// asked for.
///
/// A property only ONE grant calls for is required CONDITIONALLY — of a create that states
/// that grant and of no other — so the descriptor states the grants it is required for
/// ([`required_for_grants`]) rather than being reported required of every create of the type.
/// WHICH grant that is follows the connector: the catalog records per connector the grant its
/// own authorization flow obtains a token by ([`ConnectorProfile::grant`]), and a connector
/// whose provider authorizes its client rather than a user calls for those properties of that
/// grant's creates instead.
///
/// Each member is published from the connector's OWN descriptor of it where the catalog
/// records one ([`ConnectorProfile::published_oauth2_properties`]), over the descriptor every
/// connector authorized through an OAuth2 authorization server carries — the same rule the
/// create properties and the script options already follow.
///
/// `connector` is the name the catalog publishes this connector under: the descriptors of the
/// client application the CALLER registered name the provider the application was built with,
/// which is this connector's own ([`user_managed_client_id_description`]).
fn oauth2_properties(
    profile: Option<&ConnectorProfile>,
    connector: &str,
) -> HashMap<String, Property> {
    // The provider the caller's own connected app is registered WITH, which the descriptors of
    // that app name: the provider recorded on this connector's own row where the catalog names
    // it apart from the product the type is listed under ([`ConnectorProfile::provider`]), and
    // otherwise the product's own published name.
    let connector = profile
        .and_then(|profile| profile.provider)
        .unwrap_or(connector);
    // What the client application the CALLER registered with that provider IS: the account THIS
    // connector's catalog publishes of it where its row records one
    // ([`ConnectorProfile::client_application_descriptions`]), and otherwise the account every
    // connector authorized through a provider's authorization server publishes. ONE account per
    // value, read here, so the member of the configuration and the key a create states the same
    // value under cannot describe it differently.
    let client_id_description = profile
        .and_then(ConnectorProfile::client_application_id_description)
        .map_or_else(
            || user_managed_client_id_description(connector),
            ToString::to_string,
        );
    let client_secret_description = profile
        .and_then(ConnectorProfile::client_application_secret_description)
        .map_or_else(
            || user_managed_client_secret_description(connector),
            ToString::to_string,
        );
    // An address of the provider's own authorization server, as the connector publishes it.
    //
    // Where the connector's catalog publishes ONE address, the SERVICE is what supplies it: the
    // descriptor reports it as the value the property takes when a create states none and as the
    // one value it admits, says what the catalog records that address to be, and states no form
    // of its own, because a caller that writes nothing has nothing to validate. Where it
    // publishes SEVERAL — one per environment of the product, or one per version of the
    // provider's API — the caller PICKS one when the connection is created, so those are the
    // values the property admits, each under the label it is published by. Where the catalog
    // publishes none the address is the TENANT's own, so the caller writes it when the connection
    // is created and its value takes the form such an address is written in;
    // `due_of_every_create` is whether the connection can be authorized at all without it, which
    // is what makes such an address required rather than conditional.
    //
    // WHICH of the three a given connector's endpoint is, is RECORDED on that connector's own row
    // ([`ConnectorProfile::oauth2_properties`]): a provider that runs one server for everyone may
    // still have the address written by the caller and matched against the form that one address
    // takes, which is what such a row states over the shared descriptor.
    //
    // `service_supplied_phase` is the phase a published address is read at, which is the phase
    // the exchange that uses it happens in.
    let endpoint = |name: &str,
                    description: &str,
                    published: &[PublishedValue],
                    due_of_every_create: bool,
                    service_supplied_phase: &str| {
        let Some(default) = published.first() else {
            let stated = property(
                name,
                description,
                due_of_every_create,
                PROPERTY_TYPE_USER_INPUT,
            );
            // The phase an endpoint is read at is the phase of the EXCHANGE that uses it,
            // whoever writes the address: a caller that writes the address of the server the
            // user is sent to still has it read in the authorization exchange, so an endpoint
            // the catalog publishes no address for is reported at the same phase as one it
            // does.
            return url_valued(supplied_at(stated, service_supplied_phase));
        };
        // The one address the catalog publishes for the endpoint is the service's own to
        // supply, and the account the catalog records of it is what the descriptor says the
        // value is: a client renders the connector's own sentence beside the field rather than
        // the sentence every provider's endpoint shares.
        if published.len() == 1 {
            let mut endpoint = supplied_at(
                read_only_property(name, default.description.unwrap_or(description)),
                service_supplied_phase,
            );
            endpoint.allowed_values =
                Some(published.iter().map(published_allowed_value).collect());
            endpoint.default_value = Some(default.value.to_string());
            return endpoint;
        }
        // Several addresses: the caller states which environment of the product the connection
        // is created against, so the value is the caller's and the published addresses are the
        // ones it admits. WHICH of them it states is read in the same exchange the one published
        // address is read in — picking between a provider's regions or environments does not move
        // the endpoint to another phase of the connection's life — so a published endpoint is
        // reported at the phase of the exchange that uses it however many addresses the catalog
        // publishes for it.
        let mut endpoint = supplied_at(
            property(name, description, false, PROPERTY_TYPE_USER_INPUT),
            service_supplied_phase,
        );
        endpoint.allowed_values = Some(published.iter().map(published_allowed_value).collect());
        endpoint.default_value = Some(default.value.to_string());
        endpoint
    };
    let token_urls = profile.map_or(&[][..], |profile| profile.token_urls);
    let authorization_code_urls = profile.map_or(&[][..], |profile| profile.authorization_code_urls);
    // The grant this connector's own authorization flow obtains its token by: the grant the
    // conditional requirements of its credentials name, which is the authorization-code grant
    // unless the connector's catalog records another.
    let connector_grants = [profile.map_or(
        OAUTH2_GRANT_AUTHORIZATION_CODE,
        ConnectorProfile::obtained_by_the_grant,
    )];
    // The grants a create of a connection of THIS type may state: the grant the connector's own
    // authorization flow obtains its token by, and no other — a connector is authorized the one
    // way its own flow is, so its grant property admits that value alone and takes it when a
    // create states none, whether the catalog records the grant on the connector's own row or
    // the connector is authorized the way every connector recording none is
    // ([`ConnectorProfile::obtained_by_the_grant`]). The value is published under the LABEL of
    // the grant, with that label as the account of it, as the catalog publishes an admitted
    // value it names at all.
    let grant_type = {
        let grant = connector_grants[0];
        let label = display_label(grant);
        let mut admitted = allowed_value(grant, Some(label.clone()));
        admitted.display_name = Some(label);
        let mut property = required_input("OAuth2GrantType", &grant_type_description(connector));
        property.allowed_values = Some(vec![admitted]);
        defaulting(property, grant)
    };
    // The access the connector's own catalog records its token is asked for, where its row
    // records any.
    let published_scope = profile.and_then(|profile| profile.scope);
    // The scopes the token of a connection of this type is asked for: the access an OAuth2
    // authorization asks the provider for, which the exchange carries in the BODY of the request
    // it posts, published under the member's own name because that is the name the model binds
    // the value under. The access a connector's token is asked for is the CONNECTOR's own — it
    // is the access its driver needs to read the entities the connector reads, not a choice a
    // create makes — so the service supplies it and the caller reads it, whether or not the
    // connector's own row records the access it asks for; a row that records one publishes it as
    // the value the property takes.
    let mut scope = required_for_grants(
        supplied_at(
            read_only_property("Scope", SCOPE_DESCRIPTION),
            PHASE_AUTHENTICATION,
        ),
        &connector_grants,
    );
    scope.property_location = Some(PROPERTY_LOCATION_BODY.to_string());
    scope.default_value = published_scope.map(ToString::to_string);

    let shared = property_map(vec![
        grant_type,
        // The token endpoint is the PROVIDER's: the connector publishes the address of it and
        // the caller reads it, except where the address belongs to the caller's own tenant of
        // the product, which only the caller knows — and then no token can be obtained without
        // it, so every create of such a connection states it. The connection carries the
        // address from its creation whoever supplies it, and the token it obtains there is
        // obtained by the grant this connector's own flow uses, which is what its condition
        // names.
        required_for_grants(
            endpoint(
                "TokenUrl",
                TOKEN_URL_DESCRIPTION,
                token_urls,
                true,
                PHASE_CONNECTION_CREATION,
            ),
            &connector_grants,
        ),
        // The authorization endpoint is the one the USER is sent to, and only the leg of one
        // grant sends them: a create that states another grant supplies no address at all, so
        // what the descriptor states is the grant whose creates it is due of
        // ([`required_for_grants`]) and not a requirement of every create. It is read in the
        // authorization exchange itself, which is the phase a published address is read at.
        required_for_grants(
            endpoint(
                "AuthorizationCodeUrl",
                AUTHORIZATION_CODE_URL_DESCRIPTION,
                authorization_code_urls,
                false,
                PHASE_AUTHENTICATION,
            ),
            &connector_grants,
        ),
        // The code itself is a value the CALLER carries back from the authorization server
        // and states on the create, and the catalog describes it by what it is: a property
        // the caller supplies, and not one of the credentials the connection holds (those
        // are the client application's secret and the token obtained with the code).
        required_for_grants(
            optional_input("AuthorizationCode", AUTHORIZATION_CODE_DESCRIPTION),
            &connector_grants,
        ),
        optional_input(
            "RedirectUri",
            "The URI the authorization server returns the user to with the authorization code, \
             used again when that code is exchanged for an access token.",
        ),
        // The scopes a token is asked for, as the catalog publishes the descriptor of the OAuth2
        // structure's own member: the access the connector asks for is the value it takes when a
        // create states none, and the exchange carries the value in the body of the request it
        // posts.
        scope,
        // The client application the CALLER manages: the service holds no application the
        // caller registered with the provider, so a create authorizing through one NAMES it —
        // its id is due of every create that does, which is the case each of the pair states as
        // its condition rather than being reported required of every create of the type.
        required_for_caller_managed_client_application(
            labelled(
                required_input(
                    "UserManagedClientApplicationClientId",
                    &client_id_description,
                ),
                USER_MANAGED_CLIENT_ID_DISPLAY_NAME,
            ),
            connector_grants[0],
        ),
        required_for_caller_managed_client_application(
            optional_secret(
                "UserManagedClientApplicationClientSecret",
                &client_secret_description,
            ),
            connector_grants[0],
        ),
        // The client application THIS SERVICE registered with the provider: the reference to
        // it is stated on the create, by a create that authorizes through it.
        required_for_service_managed_client_application(
            supplied_at(
                read_only_property(
                    "AWSManagedClientApplicationReference",
                    AWS_MANAGED_CLIENT_REFERENCE_DESCRIPTION,
                ),
                PHASE_CONNECTION_CREATION,
            ),
            connector_grants[0],
        ),
        // The keys a CREATE states each OAuth2 value under, which are values of the modelled
        // `ConnectionPropertyKey` enum rather than members of the OAuth2 structures: the
        // configuration publishes a descriptor per key a create of an OAuth2 connection may
        // send, beside the structural descriptor of the same value, so a client collecting
        // the create's properties finds every one of them here.
        //
        // Which client application a connection is authorized through is chosen in the
        // authorization exchange itself, so the choice is reported at that phase, and it is
        // the authorization-code grant's leg that has one to make. The choice itself is a
        // value of two states rather than text the caller writes, which is the type the
        // catalog publishes for it ([`boolean_valued`]).
        required_for_grants(
            supplied_at(
                boolean_valued(allowing(
                    defaulting(
                        optional_input(
                            "UseAWSManagedClientApplication",
                            USE_AWS_MANAGED_CLIENT_APPLICATION_DESCRIPTION,
                        ),
                        "true",
                    ),
                    &BOOLEAN_VALUES,
                )),
                PHASE_AUTHENTICATION,
            ),
            &connector_grants,
        ),
        labelled(
            read_only_property(
                "AWS_MANAGED_CLIENT_APPLICATION_CLIENT_ID",
                AWS_MANAGED_CLIENT_ID_DESCRIPTION,
            ),
            AWS_MANAGED_CLIENT_ID_DISPLAY_NAME,
        ),
        // The credential the caller's own client application is presented with is one the
        // CALLER has to supply — the service holds no secret of an application it did not
        // register — so the descriptor is published required, over the case that requirement
        // applies in.
        required_for_caller_managed_client_application(
            labelled(
                secret_property(
                    "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
                    &client_secret_description,
                ),
                USER_MANAGED_CLIENT_SECRET_DISPLAY_NAME,
            ),
            connector_grants[0],
        ),
        // The scopes a create states for the token, which the authorization exchange asks
        // the provider for: the same value the structural `Scope` descriptor publishes, and
        // asked for at the same phase. The connector is what publishes the access its own token
        // is asked for, so a create that states none is authorized for the published scopes
        // just the same — which is what makes the key one the caller MAY state rather than one
        // every create of an OAuth2 connection has to.
        supplied_at(
            labelled(
                optional_input("OAuthScopes", OAUTH_SCOPES_DESCRIPTION),
                OAUTH_SCOPES_CREATE_DISPLAY_NAME,
            ),
            PHASE_AUTHENTICATION,
        ),
        // What the provider's authorization server prompts the user for is published by the
        // connector and read by the caller, in the same exchange the user is sent through. What
        // an authorization server is asked for unless the connector's own catalog records
        // another prompt is the user's CONSENT ([`CONSENT_PROMPT`]), which is what the token the
        // connection is authorized with is issued against.
        required_for_grants(
            supplied_at(
                defaulting(
                    read_only_property("Prompt", PROMPT_DESCRIPTION),
                    CONSENT_PROMPT,
                ),
                PHASE_AUTHENTICATION,
            ),
            &connector_grants,
        ),
        // The token itself is obtained by the connector's own grant, so it is due of the
        // creates that state that grant and of no other — the same condition every credential
        // of one grant's leg carries.
        required_for_grants(
            optional_secret("ACCESS_TOKEN", ACCESS_TOKEN_DESCRIPTION),
            &connector_grants,
        ),
        // The refresh token comes back from the SAME exchange the access token does — the
        // provider's token endpoint returns the pair — so it is due of the creates that state
        // the grant that exchange uses, which is this connector's own grant and not the grant
        // the token is later PRESENTED under. Naming the presenting grant would report the
        // token as due of creates a connector admitting one grant cannot make at all.
        required_for_grants(
            optional_secret("REFRESH_TOKEN", REFRESH_TOKEN_DESCRIPTION),
            &connector_grants,
        ),
        required_for_grants(
            optional_secret("JWT_TOKEN", JWT_TOKEN_DESCRIPTION),
            &[OAUTH2_GRANT_JWT_BEARER],
        ),
    ]);
    // The connector's own descriptor of a member it records one for, over the shared one.
    match profile {
        Some(profile) => profile.published_oauth2_properties(shared),
        None => shared,
    }
}

/// What the `OAuth2GrantType` property IS, as the catalog publishes the descriptor: the grant
/// a create of a connection of THIS connector obtains its access token by, stated as what
/// stating it does — asking the provider for access to the data this connector reads — so the
/// sentence names the connector whose data that is, exactly as the descriptors of the client
/// application the caller registered name the provider they registered it with
/// ([`user_managed_client_id_description`]). One sentence per connector, its one variable part
/// the name the catalog publishes that connector under.
fn grant_type_description(connector: &str) -> String {
    format!("The authorization grant type used when requesting access to your {connector} data.")
}

/// What each member of the OAuth2 configuration IS, as the catalog publishes the descriptor:
/// the model's own account of the member whose value the descriptor states
/// (`smithy_query(query="shape", shape="OAuth2Properties,OAuth2ClientApplication,OAuth2Credentials")`),
/// so the prose a client renders beside a field and the prose the API documents for the value
/// that field fills cannot disagree. A key a CREATE states one of these values under carries
/// the account of the member it states, because the two name one value.
const TOKEN_URL_DESCRIPTION: &str =
    "The URL of the provider's authentication server, where a token is obtained.";

/// See [`TOKEN_URL_DESCRIPTION`]: the authorization server's own endpoint, which the
/// authorization-code grant's first leg sends the user to.
const AUTHORIZATION_CODE_URL_DESCRIPTION: &str =
    "The URL of the provider's authorization server the user is sent to, to issue an \
     authorization code for the AUTHORIZATION_CODE grant.";

/// What the client id of the client application the CALLER registered IS, as the catalog
/// publishes the descriptor: the id of the application the caller built WITH THIS CONNECTOR's
/// provider, so the sentence names that connector — a caller reading it is told which
/// provider's connected app the value comes from and not which member of the model holds it.
fn user_managed_client_id_description(connector: &str) -> String {
    format!("Enter the clientId of your {connector} connected app.")
}

/// What the credential of that same application is; see [`user_managed_client_id_description`].
fn user_managed_client_secret_description(connector: &str) -> String {
    format!("Enter the ClientSecret of your {connector} connected app.")
}

/// The label the catalog publishes the client id of the caller's own client application under:
/// the member's words with the id of the application spelled as its provider spells it, which
/// is not how a label composed from the key's words would render it ([`display_label`]).
const USER_MANAGED_CLIENT_ID_DISPLAY_NAME: &str = "User Managed Client Application ClientId";

/// The label the catalog publishes the caller's own client secret under, for the key a create
/// states it under: what the value IS, shorter than the key spells it.
const USER_MANAGED_CLIENT_SECRET_DISPLAY_NAME: &str = "User Managed Client Secret";

/// See [`TOKEN_URL_DESCRIPTION`]; `OAuth2ClientApplication$AWSManagedClientApplicationReference`.
const AWS_MANAGED_CLIENT_REFERENCE_DESCRIPTION: &str =
    "The reference to the SaaS-side client app that is Amazon Web Services managed.";

/// See [`TOKEN_URL_DESCRIPTION`]: the client id of that same client app, which is the one the
/// connection is authorized through when the caller manages none of its own. What the catalog
/// publishes for this member is the application itself rather than the model's account of the
/// member, because the application is the service's own and not something a create states.
const AWS_MANAGED_CLIENT_ID_DESCRIPTION: &str =
    "Managed Application ClientId created and maintained by AWS";

/// The label the catalog publishes that client id under: the application the id belongs to,
/// named as the catalog names it rather than as the key spells it.
const AWS_MANAGED_CLIENT_ID_DISPLAY_NAME: &str = "AWS managed client application clientId";

/// See [`TOKEN_URL_DESCRIPTION`]; the member the choice states is
/// `OAuth2Properties$OAuth2ClientApplication`, "the client application type".
const USE_AWS_MANAGED_CLIENT_APPLICATION_DESCRIPTION: &str =
    "The client application type. For example, AWS_MANAGED or USER_MANAGED.";

/// What the `ACCESS_TOKEN` property IS, as the catalog publishes the descriptor: the token
/// itself, which is the whole of what the catalog states about it for a connector whose own
/// entry records no account of its provider's token
/// ([`ConnectorProfile::published_oauth2_properties`]).
const ACCESS_TOKEN_DESCRIPTION: &str = "Access Token";

/// What the `REFRESH_TOKEN` property is; see [`ACCESS_TOKEN_DESCRIPTION`].
const REFRESH_TOKEN_DESCRIPTION: &str = "Refresh Token";

/// See [`TOKEN_URL_DESCRIPTION`]; `OAuth2Credentials$JwtToken`.
const JWT_TOKEN_DESCRIPTION: &str =
    "The JSON Web Token (JWT) used when the authentication type is OAuth2.";

/// What the `Prompt` property IS, as the catalog publishes the descriptor: what the
/// provider's authorization server shows the user when the user is sent to it, which the
/// connector publishes and the caller reads.
const PROMPT_DESCRIPTION: &str =
    "Prompt provide helpful content to users where they\u{2019}re working.";

/// What the provider's authorization server is asked to show the user unless the connector's
/// own catalog records another prompt: the user's CONSENT to the access the token is asked
/// for, which is what the authorization-code leg of an OAuth2 authorization obtains.
const CONSENT_PROMPT: &str = "consent";

/// What the scopes a CREATE states for the token are, as the catalog publishes the
/// descriptor: the access the token is asked for, stated by the caller rather than read off
/// the connector's own published list ([`SCOPE_DESCRIPTION`], which is the same access).
const OAUTH_SCOPES_DESCRIPTION: &str = "The OAuth2 scopes the access token is requested for.";

/// The label the catalog publishes the scopes a CREATE states under: what the value IS — the
/// scopes an OAuth2 authorization asks for — rather than the words of that key's own name. The
/// scopes of the OAuth2 STRUCTURE are published under the member's own name instead, because
/// that is the name the model binds the value under.
const OAUTH_SCOPES_CREATE_DISPLAY_NAME: &str = "OAuth2 Scopes";

/// What the scopes of an OAuth2 connection ARE, as the catalog publishes the descriptor: what
/// a scope DOES — which protected resources the connected app may reach — and when the app is
/// assigned them. The same account wherever the configuration reports the scopes — as the
/// member of the OAuth2 structure and as the key a create states them under — because both name
/// one value, and the connector's own account of them is published over it where its entry
/// records one ([`ConnectorProfile::published_oauth2_properties`]).
const SCOPE_DESCRIPTION: &str =
    "Scopes further define the type of protected resources that the connected app can access. \
     You assign scopes to a connected app when you build it, and they're included with the \
     OAuth2 tokens during the authorization flow.";

/// The basic-authentication configuration of a family that authenticates that way: the user
/// name and the password a connection of it is created with, keyed by the values of the
/// modelled `ConnectionPropertyKey` enum a create states them under ([`USERNAME_PROPERTY`]
/// and [`PASSWORD_PROPERTY`]) rather than by the member names of the credential structure
/// that carries them.
///
/// Both are halves of ONE credential (`BasicAuthenticationCredentials`), so each is reported
/// as a secret and as NOTHING else: these are the keys a create states the credential itself
/// under, where the alternative of naming a secret that holds it is its own property of the
/// configuration ([`secret_arn_property`]) rather than a second type on these two — so
/// neither carries the modelled `SECRET_OR_USER_INPUT`, which is the type of a property that
/// is EITHER a credential or a plain value ([`secret_property`]).
///
/// Where the source is reached by REST requests the connector writes, each is reported with
/// the place in such a request it is sent in and the key it is sent under there
/// ([`ConnectionFamily::reached_by_rest_requests`]); a store reached by a driver of this
/// service's own writes no request for a property to sit in, so for one of those neither is
/// reported — and such a store publishes the pair at the positions it presents them at and
/// leaves each half optional, because a connection of it may name the secret that holds the
/// credential instead of carrying it.
///
/// `profile` is the CONNECTOR's own catalog, where the service records one: what the provider
/// calls each half of the credential and what the value is are published per connector, so
/// two connectors reached with an account's own credentials are not answered with one
/// account of them.
///
/// `spelled_as_written` is whether the document this pair is published in writes every name as
/// the KEY spells it rather than as a label composed from that key's words — what the catalog does
/// for a connector it publishes BY THE PROTOCOL it speaks
/// ([`ConnectionTypeEntry::rest_integration`]), the same rule its credential keys
/// ([`rest_connector_credential_descriptors`]) and the mechanisms it admits
/// ([`authentication_type_description`]) are published under, so one document spells one name
/// one way.
fn basic_authentication_properties(
    family: ConnectionFamily,
    profile: Option<&ConnectorProfile>,
    spelled_as_written: bool,
) -> HashMap<String, Property> {
    let mut properties = property_map(
        [
            (USERNAME_PROPERTY, USERNAME_DESCRIPTION, USERNAME_ORDER),
            (PASSWORD_PROPERTY, PASSWORD_DESCRIPTION, PASSWORD_ORDER),
        ]
        .into_iter()
        .map(|(name, description, order)| {
            let mut credential = property(name, description, true, PROPERTY_TYPE_SECRET);
            if spelled_as_written {
                credential.display_name = Some(name.to_string());
            }
            if family.reached_by_rest_requests() {
                credential.key_override = Some(name.to_lowercase());
                credential.property_location = Some(PROPERTY_LOCATION_HEADER.to_string());
                return credential;
            }
            // A store this service reaches with a DRIVER of its own publishes the pair at the
            // positions it presents them at, and leaves each half optional: such a connection
            // may name the Secrets Manager secret that holds the credential instead of
            // carrying it ([`secret_arn_property`]), so neither half is due of every create.
            credential.required = false;
            ordered(credential, order)
        })
        .collect(),
    );
    // The connector's OWN account of a half of the credential, where the catalog records one:
    // what the provider calls the value and what the value is are published per connector, the
    // same rule this connector's create properties and OAuth2 members already follow. What
    // such a descriptor states nothing of stays as the shared one publishes it — the key the
    // connector's own requests send the value under, the place it sits in there, and the
    // position the pair is presented at.
    if let Some(profile) = profile {
        let documentation_url = connection_properties_section_url(profile.connection_type);
        for spec in profile.basic_authentication_properties {
            let mut credential = spec.property(&documentation_url);
            if let Some(shared) = properties.get(spec.name) {
                credential.key_override.clone_from(&shared.key_override);
                credential
                    .property_location
                    .clone_from(&shared.property_location);
                if credential.order.is_none() {
                    credential.order = shared.order;
                }
                // A descriptor RESTATING a half the shared pair already publishes an account of
                // keeps that account and that label ([`PropertySpec::restating`]): such a row
                // records only what the connector publishes BESIDE them — whether a create of
                // this connector's connections has to carry that half at all — so the catalog
                // still states what the value is, and spells its name, once.
                if spec.description.is_empty() {
                    credential.description.clone_from(&shared.description);
                }
                if spec.display_name.is_none() {
                    credential.display_name.clone_from(&shared.display_name);
                }
            }
            properties.insert(spec.name.to_string(), credential);
        }
    }
    properties
}

/// The key a create states the port a connection's server is reached on under: the value of
/// the modelled `ConnectionPropertyKey` enum for it, which is the key a connector publishing
/// the port its own server listens on states that default under
/// ([`ConnectorProfile::default_port`]).
pub const PORT_PROPERTY: &str = "PORT";

/// The position the catalog presents the user name of an account's own credential at within
/// the authentication configuration: the first of the pair, before the password it belongs with
/// and before the secret either may be held in instead ([`SECRET_ARN_ORDER`]).
const USERNAME_ORDER: i32 = 1;

/// The position it presents the password at; see [`USERNAME_ORDER`].
const PASSWORD_ORDER: i32 = 2;

/// What the user name of an account's own credential IS, as the catalog publishes it: the
/// credential the CALLER holds, asked of the caller — the account is the caller's own, so the
/// catalog asks for it rather than describing the source it opens. A connector whose own row
/// records what its provider calls the value publishes that account over this one
/// ([`ConnectorProfile::basic_authentication_properties`]).
const USERNAME_DESCRIPTION: &str = "Enter your username.";

/// What the password of that credential is; see [`USERNAME_DESCRIPTION`].
const PASSWORD_DESCRIPTION: &str = "Enter your password.";

/// The key a create states the encryption of a JDBC-reached connection under: the value of
/// the modelled `ConnectionPropertyKey` enum for it, which is the key the family's own
/// descriptor is reported under, the key a runtime renames, and the key a runtime whose
/// driver carries its own encryption takes under no key at all.
pub const ENFORCE_SSL_PROPERTY: &str = "JDBC_ENFORCE_SSL";

/// The key a connector whose own catalog records the encryption of the connection states it
/// under: the switch itself rather than the JDBC connection the legacy type states it for, so
/// a runtime that reaches the engine through this service's own JDBC driver is handed it under
/// the legacy key instead ([`ENFORCE_SSL_PROPERTY`], which is what such a runtime renames it
/// to).
pub const ENGINE_ENCRYPTION_PROPERTY: &str = "ENFORCE_SSL";

/// The key a create states the server a connection's engine runs on under: the value of the
/// modelled `ConnectionPropertyKey` enum for it, which is the key every engine reached by its
/// address is published with.
pub const HOST_PROPERTY: &str = "HOST";

/// The key a create states the database of that engine under; see [`HOST_PROPERTY`].
pub const DATABASE_PROPERTY: &str = "DATABASE";

/// The key a create states the schema of that database under; see [`HOST_PROPERTY`].
pub const SCHEMA_PROPERTY: &str = "SCHEMA";

/// The key a create states the warehouse a statement runs on under; see [`HOST_PROPERTY`].
pub const WAREHOUSE_PROPERTY: &str = "WAREHOUSE";

/// The key a create states the user name of a basic credential under: the value of the
/// modelled `ConnectionPropertyKey` enum for it, which is the key the credential descriptor
/// is reported under too, so the key a create sends the value under and the key the
/// descriptor is addressed by cannot disagree.
pub const USERNAME_PROPERTY: &str = "USERNAME";

/// The key a create states the password of a basic credential under; see
/// [`USERNAME_PROPERTY`].
pub const PASSWORD_PROPERTY: &str = "PASSWORD";

/// Where a property of a REST-reached connector travels in the request it writes: the
/// request HEADER, one of the modelled `PropertyLocation` values
/// ([`crate::ops::types::PROPERTY_LOCATION_VALUES`]), which is where HTTP credentials are
/// carried.
const PROPERTY_LOCATION_HEADER: &str = "HEADER";

/// Where such a property travels when the connector writes it into the PATH of the request it
/// makes: the segment of the provider's own address the value fills in — the tenant, site or
/// account a request is addressed under. See [`PROPERTY_LOCATION_HEADER`].
const PROPERTY_LOCATION_PATH: &str = "PATH";

/// Where it travels when the connector writes it into the QUERY of that request; see
/// [`PROPERTY_LOCATION_HEADER`].
const PROPERTY_LOCATION_QUERY_PARAM: &str = "QUERY_PARAM";

/// The custom-authentication configuration of a connector that authenticates that way: the
/// credentials the CONNECTOR ITSELF defines the keys of
/// (`AuthenticationConfigurationInput$CustomAuthenticationCredentials`), so the properties
/// reported are those keys — one descriptor per credential that connector's own catalog
/// records, keyed as a create states it.
///
/// A connector whose own credential keys the catalog records nothing of reports the
/// credential MAP itself instead, because the one thing known about such a connector is that
/// its credentials are keyed by keys it defines. That is also what a type an account
/// REGISTERED reports when its registration declared no authentication parameters.
fn custom_authentication_properties(
    profile: Option<&ConnectorProfile>,
) -> HashMap<String, Property> {
    let credentials: Vec<Property> = profile
        .map(|profile| {
            let documentation_url = connection_properties_section_url(profile.connection_type);
            profile
                .credentials
                .iter()
                .map(|credential| credential.property(&documentation_url))
                .collect()
        })
        .unwrap_or_default();
    if credentials.is_empty() {
        return property_map(vec![secret_property(
            "CustomAuthenticationCredentials",
            "The credentials the connector itself defines the keys of.",
        )]);
    }
    property_map(credentials)
}

/// A property the caller must supply.
fn required_input(name: &str, description: &str) -> Property {
    property(name, description, true, PROPERTY_TYPE_USER_INPUT)
}

/// A property the caller may supply.
fn optional_input(name: &str, description: &str) -> Property {
    property(name, description, false, PROPERTY_TYPE_USER_INPUT)
}

/// A credential: required, and supplied as a SECRET and as nothing else.
///
/// The place a credential may be held INSTEAD of on the connection — the Secrets Manager
/// secret the connection names — is its own property of the configuration
/// ([`secret_arn_property`]) and not a second type on the credential itself, so a credential
/// descriptor carries [`PROPERTY_TYPE_SECRET`] alone and never the modelled
/// `SECRET_OR_USER_INPUT`, which is the type of a property that is EITHER a credential or a
/// plain value — what a REGISTERED connector's declaration may state of one of its own
/// properties, and what no credential of a connector the service ships is.
fn secret_property(name: &str, description: &str) -> Property {
    property(name, description, true, PROPERTY_TYPE_SECRET)
}

/// The same credential, where supplying it is conditional rather than required: the caller
/// supplies it only for the grant or the client application it belongs to.
fn optional_secret(name: &str, description: &str) -> Property {
    let mut property = secret_property(name, description);
    property.required = false;
    property
}

/// A property the SERVICE supplies and the caller only reads
/// ([`PROPERTY_TYPE_READ_ONLY`]).
fn read_only_property(name: &str, description: &str) -> Property {
    property(name, description, false, PROPERTY_TYPE_READ_ONLY)
}

/// The same property under the label the catalog PUBLISHES for it, where that label names
/// what the value is rather than the words of the property's own name ([`display_label`],
/// which is the label of every property the catalog publishes no other for).
fn labelled(mut property: Property, label: &str) -> Property {
    property.display_name = Some(label.to_string());
    property
}

/// The same property, whose value is written in the TEMPLATE the catalog publishes for it: the
/// parts the value is composed of, each named as the template names it, which is what a client
/// composes the value from ([`PropertySpec::formatted_as`] records the same thing for a
/// descriptor a connector's own row publishes).
fn written_as(mut property: Property, format: &str) -> Property {
    property.format = Some(format.to_string());
    property
}

/// What the TABLE option of a source reached by a JDBC driver IS, as the catalog publishes the
/// descriptor: the table a job reads or writes, addressed within a schema where the store
/// supports schemas and in the default schema where the value names none.
///
/// RECORDED catalog text: the same sentence this service's own documentation states for the
/// option, which is the one the catalog publishes for every store that driver reaches.
const JDBC_TABLE_OPTION_DESCRIPTION: &str =
    "For JDBC data stores that support schemas within a database, specify schema.table-name. \
     If a schema is not provided, then the default schema is used.";

/// The template that value is written in; see [`JDBC_TABLE_OPTION_DESCRIPTION`].
const JDBC_TABLE_OPTION_FORMAT: &str = "${schema}.${table}";

/// The label the catalog publishes that option under: the thing addressed, named as the
/// catalog names it rather than as the words of the option's own key.
const JDBC_TABLE_OPTION_DISPLAY_NAME: &str = "Table";

/// The key a create names the role a connection reaches its source as under: the value of
/// the modelled `ConnectionPropertyKey` enum for a role, which is the key every connection
/// of this surface names one under.
pub const ROLE_ARN_PROPERTY: &str = "ROLE_ARN";

/// The descriptor of that role, as the catalog publishes it: a property the caller may
/// supply, since a connection naming none is reached as the role of the job that uses it.
/// One descriptor for the one key, so a connector the service ships and a type an account
/// registered describe the role the same way.
#[must_use]
pub fn role_arn_property() -> Property {
    let mut role = labelled(
        optional_input(ROLE_ARN_PROPERTY, ROLE_ARN_DESCRIPTION),
        ROLE_ARN_DISPLAY_NAME,
    );
    // The value is an ARN, which is a FORM, so the descriptor states it the way the secret's
    // own descriptor states the form of a secret ARN ([`secret_arn_property`]).
    role.validations = Some(vec![regex_validation(
        ROLE_ARN_PATTERN,
        ARN_VALIDATION_DESCRIPTION,
    )]);
    role
}

/// What the role property IS, as the catalog publishes the descriptor: the role of the
/// caller's own account the service reaches the source, the secret holding its credentials
/// and the placement of the connection as.
const ROLE_ARN_DESCRIPTION: &str = "Specify an IAM role from your account that will be used \
                                    to access AWS Secret Manager and assign IP if VPC is \
                                    specified.";

/// The label of the role property: the kind of role it names.
const ROLE_ARN_DISPLAY_NAME: &str = "IAM service role";

/// The key a Spark script names the entity it reads or writes under, and the descriptor's
/// own name.
const ENTITY_NAME_OPTION: &str = "ENTITY_NAME";

/// What the entity option IS, as the catalog publishes the descriptor: the entity of the
/// source a job works on, which the caller picks from the ones the source holds.
const ENTITY_NAME_DESCRIPTION: &str = "Select your datastore entity";

/// The key a create of a connection of a REST-reached type states its BASE URL under: one
/// key for every such type, whatever the registration called its declaration, because the
/// declaration is the member `ConnectionPropertiesConfiguration$Url`.
pub const BASE_URL_PROPERTY: &str = "URL";

/// What the base URL property IS, as the catalog publishes the descriptor: the base address a
/// connection of a REST-reached type is created with. A declaration states no prose of its own
/// (`ConnectorProperty` has no such member), so the prose is the catalog's published text for
/// the key and not a sentence composed about the declaration.
const BASE_URL_DESCRIPTION: &str = "baseUrl to be used for connecting to the REST Connection \
                                    type.";

/// The text the catalog publishes for the same key on a connector it publishes BY THE PROTOCOL
/// that connector speaks: the address a connection of such a type is created with, stated as the
/// catalog states it for the connectors it publishes that way.
///
/// RECORDED catalog text, held per kind of connector like the label and the form of the stored
/// secret are ([`REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME`]): the recorded answer for a connector
/// published by its protocol carries this sentence and the recorded answer for a type an account
/// REGISTERED carries [`BASE_URL_DESCRIPTION`], so neither is composed from the other.
pub(super) const REST_CONNECTOR_BASE_URL_DESCRIPTION: &str =
    "Url to be used for connecting to the REST Connection type.";

/// The label the catalog publishes that key under for such a connector: the thing named — an
/// address — rather than the key as written, which is how a label composed from the key's own
/// words would render it ([`display_label`]). Recorded beside the text above, for the same
/// reason.
pub(super) const REST_CONNECTOR_BASE_URL_DISPLAY_NAME: &str = "Url";

/// What a validation of an ADDRESS requires of the value: a URL, stated the way the catalog
/// states the form of an ARN-valued property ([`ARN_VALIDATION_DESCRIPTION`]). One
/// requirement for every address-valued property of this document — the base URL of a
/// REST-reached type ([`published_base_url`]) and an endpoint of a provider's own
/// authorization server the caller supplies ([`url_valued`]).
const URL_VALIDATION_DESCRIPTION: &str = "Entry must be in valid url format";

/// The pattern the base URL is matched against, as the catalog publishes it: the address of an
/// endpoint reached over HTTPS — which is what a REST source's API is reached over — whose
/// authority carries no embedded credentials, whose host is written as labels with an optional
/// top-level domain, whose port, where it states one, is one of the ports an HTTPS endpoint is
/// served on, and whose host, path, query and fragment may carry the `{placeholder}` a
/// connector's own template fills in. No part of the address may carry a carriage return or a
/// line feed, written out or percent-encoded, so a value cannot smuggle a second request line
/// into the address.
///
/// RECORDED catalog text — fixed per property, with no request- or state-derived part: this is
/// the published form a caller compiles to validate a connection's base URL before creating
/// one, so it is the service's own expression and not an expression of equivalent intent.
/// Source: the recorded `DescribeConnectionType` answer for a REST-reached type, whose
/// `ConnectionProperties.URL` validation publishes this pattern. Written in parts for reading;
/// the published value is their concatenation.
const BASE_URL_PATTERN: &str = concat!(
    // Reached over HTTPS and nothing else.
    r"^https:\/\/",
    // No credentials embedded in the authority, which is what an `@` before the path, the
    // query or the fragment would be.
    r"(?![^\n\r?#]*@)",
    // No carriage return or line feed anywhere in the address, written out or
    // percent-encoded.
    r"(?!.*(?:\r|\n|%0[dD]|%0[aA]))",
    // The host, written as labels: each either a DNS label or a template placeholder.
    r"(?:(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?|\{[A-Za-z_][A-Za-z0-9_]*\})\.)*",
    r"(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?|\{[A-Za-z_][A-Za-z0-9_]*\})",
    // Its top-level domain, where it states one: a domain, an internationalised one, or a
    // placeholder.
    r"(?:\.(?:[A-Za-z]{2,63}|[Xx][Nn]--[A-Za-z0-9-]{2,59}|\{[A-Za-z_][A-Za-z0-9_]*\}))?",
    // The port, where it states one: one of the ports an HTTPS endpoint is served on.
    r"(?::(?:443|8443|9443))?",
    // The path, the query and the fragment, each over its own character set.
    r"(?:\/[A-Za-z0-9._~!$&'()*+,;=:@%\-\/{}]*)?",
    r"(?:\?[A-Za-z0-9._~!$&'()*+,;=:@%\/?\-{}]*)?",
    r"(?:#[A-Za-z0-9._~!$&'()*+,;=:@%\/?\-{}]*)?$",
);

/// The base URL descriptor of a REST-reached type, carrying the published key, prose and
/// value form over `declared` — the declaration a registration stated, which says whether the
/// value is required, how it is supplied, the key it is sent under, the values it admits and,
/// as its own `Name`, the label the property is rendered under (`ConnectorProperty$KeyOverride`
/// is the key to send the property under "if different from the display name", so the name a
/// declaration gives a property IS its display name). The catalog publishes the key a create
/// states the value under, what the value is and the form it takes; the registration states
/// the rest.
#[must_use]
pub fn published_base_url(declared: Property) -> Property {
    let declared_name = declared.name.clone();
    Property {
        name: BASE_URL_PROPERTY.to_string(),
        description: BASE_URL_DESCRIPTION.to_string(),
        display_name: Some(declared_name),
        validations: Some(vec![regex_validation(
            BASE_URL_PATTERN,
            URL_VALIDATION_DESCRIPTION,
        )]),
        ..declared
    }
}

/// The `JDBC_ENFORCE_SSL` property, which both JDBC-reached families carry.
fn enforce_ssl_property() -> Property {
    allowing(
        defaulting(
            optional_input(
                ENFORCE_SSL_PROPERTY,
                "Whether the JDBC connection to the data store is encrypted.",
            ),
            "false",
        ),
        &["true", "false"],
    )
}

/// One property of a connection type.
///
/// `PropertyType` and `PropertyTypes` are the same statement in two members: the list is
/// what the model binds, and the single-valued member names its PRIMARY entry — so the
/// primary is taken from the list here rather than stated twice. `DisplayName` is the label
/// of the property's own name ([`display_label`]), so the key a request sends the value
/// under and the label a console renders cannot name different properties. `DataType` is
/// the type of the VALUE, which is text unless the property admits the boolean literals
/// alone ([`allowing`]). `Validations` is the empty list for a property constrained by
/// nothing beyond its type and its allowed values, and `Phase` is reported only for a
/// property of the connection's own configuration ([`created_with`]).
fn property(name: &str, description: &str, required: bool, property_type: &str) -> Property {
    Property {
        name: name.to_string(),
        description: description.to_string(),
        required,
        default_value: None,
        property_types: vec![property_type.to_string()],
        allowed_values: None,
        data_operation_scopes: None,
        key_override: None,
        // The key the connector sends the value under and the template it writes the value
        // into are published per property by the connector's own catalog
        // ([`PropertySpec::sent_as`], [`PropertySpec::formatted_as`]), so a property no
        // catalog records either for carries neither.
        format: None,
        property_location: None,
        property_type: Some(property_type.to_string()),
        display_name: Some(display_label(name)),
        data_type: Some(DATA_TYPE_STRING.to_string()),
        phase: None,
        // The position a property is presented at and the page its value is documented on
        // are published per property by the connector's own catalog ([`ordered`],
        // [`documented`]), so a property no catalog records either for carries neither.
        order: None,
        documentation_url: None,
        validations: Some(Vec::new()),
        // The create property a descriptor's value is read from where the caller states none
        // under its own key, and whether a later update may rewrite the value, are published
        // per property by the connector's own catalog ([`PropertySpec::referencing`],
        // [`PropertySpec::fixed_once_created`]), so a property no catalog records either for
        // carries neither.
        reference: None,
        updatable: None,
        // Requiredness is stated once for a property that is simply required or not;
        // a condition is reported only where one decides it ([`required_for_grants`]).
        conditionally_required: None,
        __type: Some(PROPERTY_TYPE_TAG.to_string()),
    }
}

/// The human-readable LABEL of the property or value named `name`: the name's own words, each
/// rendered as a word of a sentence, where a word is a run between the separators a name is
/// written with — the underscores, hyphens and periods of a keyed name and the capitals of a
/// camel-cased one. Every word is rendered capitalised; a word the name SPELLS as one of the
/// abbreviations this surface writes ([`ABBREVIATIONS`]) is rendered in that abbreviation's
/// own capitals instead, which a name spelling the word in lower case throughout does not do.
///
/// Composed from the name, so no label has to be recorded beside it and a property the
/// catalog adds later is labelled the same way every one of them is.
#[must_use]
pub fn display_label(name: &str) -> String {
    let labelled: Vec<String> = name_words(name).iter().map(|word| label_of(word)).collect();
    labelled.join(" ")
}

/// The words of `name`: the underscore-, hyphen-, period- and space-separated parts of it,
/// each split again where a capital follows a lower-case letter, which is where one word of a
/// camel-cased name ends and the next begins. A dotted key names its words the way an
/// underscored one does, so each segment of such a key is a word of the label too.
fn name_words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for part in name.split(['_', '-', '.', ' ']).filter(|part| !part.is_empty()) {
        let mut word = String::new();
        for character in part.chars() {
            if character.is_uppercase() && word.chars().any(char::is_lowercase) {
                words.push(std::mem::take(&mut word));
            }
            word.push(character);
        }
        if !word.is_empty() {
            words.push(word);
        }
    }
    words
}

/// One word of a name, as a label renders it ([`display_label`]).
fn label_of(word: &str) -> String {
    // A word the name SPELLS as an abbreviation is rendered as that abbreviation, however the
    // name capitalises it: `AuthorizationCodeUrl` and `AUTHORIZATION_CODE_URL` name the same
    // property, so they cannot be labelled differently. A word the name writes in lower case
    // throughout is spelled as a word and not as an abbreviation, so it is rendered as the
    // word it is written as: the key of a credential a provider names `apiToken` is labelled
    // with that word capitalised and not with an abbreviation the key never spells.
    let spelled_as_an_abbreviation = word.chars().any(char::is_uppercase);
    if spelled_as_an_abbreviation {
        if let Some(abbreviation) = ABBREVIATIONS
            .iter()
            .find(|abbreviation| word.eq_ignore_ascii_case(abbreviation))
        {
            return (*abbreviation).to_string();
        }
    }
    // A word written in CAPITALS throughout is rendered as a word; every other word keeps the
    // letters it is written with, capitalised, because a label is a word of a sentence.
    let rendered = if word.chars().all(|character| !character.is_lowercase()) {
        word.to_lowercase()
    } else {
        word.to_string()
    };
    let mut characters = rendered.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

/// The abbreviations this surface's property names are written with, which a label renders in
/// the capitals the abbreviation is written in whether the name spells it in capitals
/// (`SECRET_ARN`) or camel-cases it (`SecretArn`).
const ABBREVIATIONS: &[&str] = &[
    "URL", "URI", "ARN", "ID", "SSL", "SSO", "API", "AWS", "IAM", "VPC", "DB",
];

/// The same property, stated when the CONNECTION is created: the phase a property of the
/// connection's own configuration is supplied at ([`PHASE_CONNECTION_CREATION`]).
#[must_use]
pub fn created_with(mut property: Property) -> Property {
    property.phase = Some(PHASE_CONNECTION_CREATION.to_string());
    property
}

/// The same property of an authentication configuration, stated at the phase its value is
/// SUPPLIED at, where the descriptor does not state that phase ITSELF.
///
/// A descriptor the connector's own catalog records a phase for keeps it
/// ([`supplied_at`]): which phase a value is due at is recorded per member, because a member
/// the authorization exchange itself consumes is due before the connection exists whoever
/// supplies it. For every other descriptor the phase follows who supplies the value: one the
/// service itself supplies and the caller only reads ([`PROPERTY_TYPE_READ_ONLY`]) takes its
/// value in the authentication exchange, so it is reported at [`PHASE_AUTHENTICATION`], while
/// one the caller states is stated when the connection is created
/// ([`PHASE_CONNECTION_CREATION`]).
///
/// One rule for every credential descriptor of the document, whichever kind of type carries
/// it: a connector the service ships and one an account registered describe the same
/// property at the same phase, because the phase is a property of how the value is supplied
/// and not of which catalog the type came from.
#[must_use]
pub fn supplied_at_credential_phase(mut property: Property) -> Property {
    if property.phase.is_some() {
        return property;
    }
    let supplied_by_the_service =
        property.property_type.as_deref() == Some(PROPERTY_TYPE_READ_ONLY);
    property.phase = Some(if supplied_by_the_service {
        PHASE_AUTHENTICATION.to_string()
    } else {
        PHASE_CONNECTION_CREATION.to_string()
    });
    property
}

/// The same property, supplied at the phase the catalog records for THIS member — the phase
/// stated per member, over the one that follows who supplies the value
/// ([`supplied_at_credential_phase`]).
#[must_use]
pub fn supplied_at(mut property: Property, phase: &str) -> Property {
    property.phase = Some(phase.to_string());
    property
}

/// The same property, whose value is an ADDRESS: the form such a value is written in, as the
/// model declares it for the one address of this configuration it binds
/// (`OAuth2Properties$TokenUrl`, `@pattern`), published as the pattern a client validates the
/// value against before sending it.
#[must_use]
pub fn url_valued(mut property: Property) -> Property {
    property.validations = Some(vec![regex_validation(
        ENDPOINT_URL_PATTERN,
        URL_VALIDATION_DESCRIPTION,
    )]);
    property
}

/// The form an address of a provider's own authorization server is written in: the pattern
/// the model declares for `OAuth2Properties$TokenUrl`
/// (`smithy_query(query="shape", shape="OAuth2Properties")`), which is the one address of
/// this configuration the model binds and so the form every such address takes.
const ENDPOINT_URL_PATTERN: &str =
    r"^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$";

/// The same property, presented at the position `order` of the map it is published in, as
/// the connector's own catalog records that position.
#[must_use]
pub fn ordered(mut property: Property, order: i32) -> Property {
    property.order = Some(order);
    property
}

/// The same property, documented on the page the connector's own catalog records for it.
#[must_use]
pub fn documented(mut property: Property, documentation_url: &str) -> Property {
    property.documentation_url = Some(documentation_url.to_string());
    property
}

/// The same credential descriptors, each at the phase its own value is supplied at
/// ([`supplied_at_credential_phase`]).
#[must_use]
pub fn at_credential_phase(properties: HashMap<String, Property>) -> HashMap<String, Property> {
    properties
        .into_iter()
        .map(|(key, property)| (key, supplied_at_credential_phase(property)))
        .collect()
}

/// The same property, required of the creates that state one of `grants` and of no other:
/// the catalog states a CONDITION per case the value has to be supplied in, each naming the
/// member that decides it ([`OAUTH2_GRANT_TYPE_CONDITION`]) and the value of that member the
/// case is, rather than reporting the property required of every create of the type.
#[must_use]
pub fn required_for_grants(mut property: Property, grants: &[&str]) -> Property {
    property.conditionally_required = Some(
        grants
            .iter()
            .map(|grant| {
                HashMap::from([(
                    OAUTH2_GRANT_TYPE_CONDITION.to_string(),
                    (*grant).to_string(),
                )])
            })
            .collect(),
    );
    property
}

/// The same property, required of a create that authorizes through the client application
/// the CALLER manages: one condition, naming the member that decides which client
/// application is used ([`CLIENT_APPLICATION_CONDITION`]) and the grant whose leg the client
/// application is presented in, because a create that authorizes through the application this
/// service registered supplies none of the caller's own.
///
/// `grant` is the grant the CONNECTOR's own authorization flow obtains its token by
/// ([`ConnectorProfile::grant`]), which is the grant whose creates such a property is due of.
#[must_use]
pub fn required_for_caller_managed_client_application(property: Property, grant: &str) -> Property {
    required_for_client_application(property, false, grant)
}

/// The same property, required of a create that authorizes through the client application
/// THIS SERVICE registered with the provider; see
/// [`required_for_caller_managed_client_application`].
#[must_use]
pub fn required_for_service_managed_client_application(
    property: Property,
    grant: &str,
) -> Property {
    required_for_client_application(property, true, grant)
}

/// The condition a client application's own property is required under: the client
/// application the create states, and the grant whose leg presents it.
fn required_for_client_application(
    mut property: Property,
    service_managed: bool,
    grant: &str,
) -> Property {
    property.conditionally_required = Some(vec![HashMap::from([
        (
            CLIENT_APPLICATION_CONDITION.to_string(),
            service_managed.to_string(),
        ),
        (OAUTH2_GRANT_TYPE_CONDITION.to_string(), grant.to_string()),
    ])]);
    property
}

/// The member of the OAuth2 configuration a condition names the client application under:
/// the key a create states the choice between the client application this service registered
/// and the caller's own under.
const CLIENT_APPLICATION_CONDITION: &str = "UseAWSManagedClientApplication";

/// What the `AuthorizationCode` property IS, as the catalog publishes the descriptor: the
/// code itself, which is the whole of what the catalog states about it.
const AUTHORIZATION_CODE_DESCRIPTION: &str = "Authorization Code";

/// The same properties, each stated when the connection is created ([`created_with`]) —
/// except the ones the connector's own catalog records a phase for, which keep it: a create
/// property the authorization exchange itself consumes (the environment of the product a
/// connection authorizes against, the tenant the provider's authorization URL is built from)
/// is due before the connection exists, so it is published at that phase and not at the
/// create's.
#[must_use]
pub fn at_connection_creation(
    properties: HashMap<String, Property>,
) -> HashMap<String, Property> {
    properties
        .into_iter()
        .map(|(key, property)| {
            if property.phase.is_some() {
                return (key, property);
            }
            (key, created_with(property))
        })
        .collect()
}

/// One value a property admits: the value, what it IS where the catalog states that, and
/// the label a console renders it under — the value AS WRITTEN, which is the only name an
/// admitted value has.
#[must_use]
pub fn allowed_value(value: &str, description: Option<String>) -> AllowedValue {
    AllowedValue {
        description,
        value: value.to_string(),
        display_name: Some(value.to_string()),
    }
}

/// The same property, whose VALUE is a choice between two states rather than text the caller
/// writes: the catalog publishes such a value's own type beside the two literals it is written
/// as ([`DATA_TYPE_BOOLEAN`]), which is what a client renders as a switch rather than as a
/// field. Recorded per property, like every other part of a descriptor.
#[must_use]
pub fn boolean_valued(mut property: Property) -> Property {
    property.data_type = Some(DATA_TYPE_BOOLEAN.to_string());
    property
}

/// The same property, with the values it admits.
fn allowing(mut property: Property, values: &[&str]) -> Property {
    property.allowed_values = Some(
        values
            .iter()
            .map(|value| allowed_value(value, None))
            .collect(),
    );
    property
}

/// The same property, with the value it takes when the caller sets none.
fn defaulting(mut property: Property, value: &str) -> Property {
    property.default_value = Some(value.to_string());
    property
}

/// The same property, narrowed to the data operations it applies to.
fn scoped(mut property: Property, operations: &[&str]) -> Property {
    property.data_operation_scopes =
        Some(operations.iter().map(|value| value.to_string()).collect());
    property
}

/// A properties map, keyed by each property's own name — which is how the create and the
/// script that read these maps address a property.
pub(super) fn property_map(properties: Vec<Property>) -> HashMap<String, Property> {
    properties
        .into_iter()
        .map(|property| (property.name.clone(), property))
        .collect()
}

/// The same properties as a map, with the options the ENVIRONMENT's own driver takes each at
/// the POSITION the catalog lists it at, the first of them at `1`: a compute environment's
/// configuration is what a client presents that environment's own settings from, and
/// presenting them is presenting them in an order.
///
/// An option addressed by a key of the vocabulary a CREATE states a connection's own
/// properties in ([`written_in_the_creates_vocabulary`]) is a setting of the connection rather
/// than of one environment's driver — a job states it the same way whichever environment it
/// runs in — so no environment presents it at a position of its own, exactly as the options
/// map a job writes into presents nothing at all ([`property_map`]).
fn at_published_positions(properties: Vec<Property>) -> HashMap<String, Property> {
    let mut presented: i32 = 0;
    properties
        .into_iter()
        .map(|property| {
            if written_in_the_creates_vocabulary(&property.name) {
                return (property.name.clone(), property);
            }
            presented = presented.saturating_add(1);
            (property.name.clone(), ordered(property, presented))
        })
        .collect()
}

/// Whether `key` is written in the vocabulary a CREATE states a connection's own properties in:
/// upper case, with underscores between its words and digits where it numbers something, as
/// every value of the modelled `ConnectionPropertyKey` enum is written
/// (`smithy_query(query="shape", shape="ConnectionPropertyKey")`). A key written any other way
/// is a key the compute environment's own DRIVER names, in that driver's own spelling.
fn written_in_the_creates_vocabulary(key: &str) -> bool {
    !key.is_empty()
        && key.chars().all(|character| {
            character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
        })
}
