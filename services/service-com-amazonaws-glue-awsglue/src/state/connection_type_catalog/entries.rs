// SPDX-License-Identifier: CC0-1.0

//! The catalog ENTRIES themselves: one row per connection type the service serves.
//!
//! `DescribeConnectionType` is a read of this catalog, so what it answers for a type is
//! the row recorded here for that type and nothing else — two types reached the same way
//! still differ in what the service publishes about them, and a name with no row is no
//! connection type at all.
//!
//! A row carries the type's own PUBLISHED data: the vendor id the connector is published
//! under, the categories a client filters the listing by, the authentication types a
//! connection of it may be created with (the values of the modelled `AuthenticationType`
//! enum, which is the key space of `AuthenticationConfigurationInput$AuthenticationType`),
//! the data operations a job may run against its source, the compute environments it can be
//! used from, and the three capability flags published beside those lists. None of it is
//! computed from the type's name or from the connectivity family it is filed under: the
//! catalog publishes these per TYPE, so two connectors reached the same way are published
//! with whatever each of them supports.
//!
//! What the row does state about the WAY a connection of the type reaches its source is the
//! connectivity [`ConnectionFamily`] — and that decides the property, option and
//! physical-placement descriptors alone, because the model's own key spaces
//! (`ConnectionPropertyKey`, the members of `PhysicalConnectionRequirements`) state those per
//! way of reaching a source rather than per product.
//!
//! The rows are the values of the modelled `ConnectionType` enum
//! ([`crate::ops::types::CONNECTION_TYPE_VALUES`]), which is the key space of
//! `ConnectionInput$ConnectionType`: a type a connection can be created with is a type this
//! read describes, and the two sets are held equal by the crate's tests. The authentication
//! types of a row are the ones the connector that reaches that product authenticates with:
//! a SaaS source whose vendor runs an OAuth2 authorization server is reached with `OAUTH2`,
//! one reached with an account's user name and password or API key pair with `BASIC`, one
//! reached with a vendor API token with `CUSTOM`, and an Amazon Web Services service with
//! the caller's own `IAM` identity.
//!
//! RECORDED catalog data. Source: the recorded `ListConnectionTypes` page, whose brief for a
//! type carries that type's published vendor id, categories and capabilities — the rows for
//! `ADOBEANALYTICS`, `ASANA`, `AZURECOSMOS`, `AZURESQL`, `BIGQUERY`, `CLOUDERAHIVE` and
//! `CLOUDERAIMPALA` are the ones that page discloses, and `BIGQUERY` is why none of this can
//! follow the family: it is read through the
//! vendor's own API and is published as a DATABASE, under this service's own vendor id, usable
//! from a federated catalog. The two Cloudera rows are why the COMPUTE ENVIRONMENTS cannot
//! follow it either: both are relational engines reached the same way as `AZURESQL`, and the
//! catalog publishes them as FEDERATED-CATALOG connectors — usable from the federated-catalog
//! environment alone, read there rather than written, and published as federating — where it
//! publishes `AZURESQL` for the Spark runtime, read and written, federating nothing. A type
//! usable from the federated-catalog environment alone is published read-only, because what
//! queries it is a catalog federation.
//! A type whose brief the recorded page does not disclose carries
//! the capability set every disclosed brief shows for a connector of its kind — the Spark
//! runtime, no federated query and no proxy of the caller's — because a flag or an environment
//! published without the catalog being recorded as publishing it claims a capability the
//! connector may not have, which is what a client gates its connector choice on.

use super::*;

/// A connector reached with the OAuth2 authorization server the vendor runs.
const OAUTH2_ONLY: &[&str] = &[AUTHENTICATION_TYPE_OAUTH2];
/// A connector reached either through the vendor's OAuth2 authorization server or with a
/// vendor API token, whichever the caller holds.
const OAUTH2_OR_API_TOKEN: &[&str] = &[AUTHENTICATION_TYPE_OAUTH2, AUTHENTICATION_TYPE_CUSTOM];
/// A connector reached either with an account's own credentials or through the vendor's
/// OAuth2 authorization server.
const BASIC_OR_OAUTH2: &[&str] = &[AUTHENTICATION_TYPE_BASIC, AUTHENTICATION_TYPE_OAUTH2];
/// The same pair, as a connector whose catalog publishes the vendor's authorization server
/// FIRST records it: the order the types are published in is the connector's own, so it is
/// recorded per row like everything else of that row rather than derived from the pair.
const OAUTH2_OR_BASIC: &[&str] = &[AUTHENTICATION_TYPE_OAUTH2, AUTHENTICATION_TYPE_BASIC];
/// A connector reached with an account's user name and password, or with an API key pair
/// supplied the same way.
const BASIC_ONLY: &[&str] = &[AUTHENTICATION_TYPE_BASIC];
/// A connector reached with a vendor API token, whose keys the connector itself defines.
const API_TOKEN: &[&str] = &[AUTHENTICATION_TYPE_CUSTOM];
/// A store Glue reaches with a driver of its own, which may be configured with an account's
/// credentials, with credentials the connector defines, or with the caller's identity.
const DRIVER_SUPPLIED: &[&str] = &[
    AUTHENTICATION_TYPE_BASIC,
    AUTHENTICATION_TYPE_CUSTOM,
    AUTHENTICATION_TYPE_IAM,
];
/// An Amazon Web Services service, reached with the identity the caller's credentials speak
/// for, so the connection carries no credentials of its own.
const IAM_ONLY: &[&str] = &[AUTHENTICATION_TYPE_IAM];
/// Amazon Redshift, which runs a view's SQL either as a database user or as the caller.
const BASIC_OR_IAM: &[&str] = &[AUTHENTICATION_TYPE_BASIC, AUTHENTICATION_TYPE_IAM];
/// A connector reached with the credentials the CONNECTOR itself defines the keys of first,
/// then through the vendor's authorization server, then with an account of the source: the
/// order the types are published in is the row's own ([`OAUTH2_OR_BASIC`] states the same of
/// the pair), so a warehouse whose users authenticate by a KEY PAIR publishes that mechanism
/// first ([`CONNECTOR_PROFILES`](super::CONNECTOR_PROFILES) records what that row names it).
const KEY_PAIR_OAUTH2_OR_BASIC: &[&str] = &[
    AUTHENTICATION_TYPE_CUSTOM,
    AUTHENTICATION_TYPE_OAUTH2,
    AUTHENTICATION_TYPE_BASIC,
];
/// A path into a VPC, which reaches no data source of its own and so takes no credentials.
const NO_CREDENTIALS: &[&str] = &[];

/// The data operations published for a source a job both reads and writes.
const READ_AND_WRITE: &[&str] = &[DATA_OPERATION_READ, DATA_OPERATION_WRITE];
/// The data operations published for a source a job only reads.
const READ_ONLY: &[&str] = &[DATA_OPERATION_READ];
/// The data operations published for an entry that reaches no data source at all.
const NO_DATA_OPERATION: &[&str] = &[];

/// The compute environments published for a connector run by the Glue Spark runtime, which is
/// every environment the recorded briefs publish for a connector of their kind.
const SPARK: &[&str] = &[COMPUTE_ENVIRONMENT_SPARK];
/// The compute environments published for a connector that is run by the Spark runtime and is
/// also queryable through a federated catalog.
const SPARK_AND_ATHENA: &[&str] = &[COMPUTE_ENVIRONMENT_SPARK, COMPUTE_ENVIRONMENT_ATHENA];
/// The compute environments published for a connector that is queryable through a FEDERATED
/// CATALOG and from no Glue runtime of its own: the engine a view's Athena dialect is validated
/// against, and a store whose connector the catalog publishes for a catalog federation rather
/// than for the Spark runtime.
const ATHENA: &[&str] = &[COMPUTE_ENVIRONMENT_ATHENA];
/// The compute environments published for a store whose connector the catalog publishes for
/// every runtime it ships one for: the Spark runtime, the Python shell runtime and a catalog
/// federation's own engine, which is what a store a FEDERATED QUERY reaches through a connector
/// of this service's own is published for.
const SPARK_PYTHON_AND_ATHENA: &[&str] = &[
    COMPUTE_ENVIRONMENT_SPARK,
    COMPUTE_ENVIRONMENT_PYTHON,
    COMPUTE_ENVIRONMENT_ATHENA,
];
/// The compute environments published for a type no Glue compute environment uses: an Amazon
/// Redshift view validation is run by Redshift itself.
const NO_COMPUTE_ENVIRONMENT: &[&str] = &[];

/// The categories published for a store a job reads and writes through a driver.
const DATABASE: &[&str] = &[CATEGORY_DATABASE];
/// The categories published for an application read through its vendor's own API.
const SAAS: &[&str] = &[CATEGORY_SAAS];
/// The categories published for a record stream.
const STREAM: &[&str] = &[CATEGORY_STREAM];
/// The categories published for an endpoint files are transferred from and to.
const FILE_TRANSFER: &[&str] = &[CATEGORY_FILE_TRANSFER];
/// The categories published for a service of this cloud.
const AWS_SERVICE: &[&str] = &[CATEGORY_AWS];
/// The categories published for a path into a VPC.
const NETWORK_PATH: &[&str] = &[CATEGORY_NETWORK];
/// The categories published for a connector the customer supplies or subscribes to.
const SUBSCRIBED_CONNECTOR: &[&str] = &[CATEGORY_CONNECTOR];
/// The categories published for an engine a catalog view's SQL is validated against.
const VIEW_VALIDATION: &[&str] = &[CATEGORY_VIEW_VALIDATION];

/// One row of the service's connection-type catalog: everything the service publishes about
/// ONE connection type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionTypeEntry {
    /// The type this row is the catalog entry of — a value of the modelled `ConnectionType`
    /// enum.
    pub connection_type: &'static str,
    /// How a connection of this type reaches its source, which decides its properties,
    /// options and physical placement — and nothing the catalog publishes about the type.
    pub family: ConnectionFamily,
    /// The vendor id the catalog publishes the connector of this type under ("the name of the
    /// vendor or provider that created or maintains this connection type",
    /// `ConnectionTypeBrief$Vendor`): this service's own id
    /// ([`CONNECTOR_VENDOR_SELF`](super::CONNECTOR_VENDOR_SELF)) where it maintains the
    /// connector, and the id the connector is published under where its own vendor does —
    /// `None` for a connector the catalog publishes by the PROTOCOL it speaks rather than
    /// under a vendor id of its own ([`rest_connector`], [`provider_key_application`]).
    pub vendor: Option<&'static str>,
    /// The categories the catalog files this type under, which "help users filter and find
    /// appropriate connection types based on their use cases"
    /// (`ConnectionTypeBrief$Categories`), each a TOKEN of the catalog's own filtering
    /// vocabulary rather than a label a console renders.
    pub categories: &'static [&'static str],
    /// The authentication types a connection of this type may be created with, in the order
    /// the modelled `AuthenticationType` enum declares them.
    pub authentication_types: &'static [&'static str],
    /// The data operations a job may run against this type's source, as the values of the
    /// modelled `DataOperation` enum.
    pub data_operations: &'static [&'static str],
    /// The compute environments a connection of this type can be used from, as the values of
    /// the modelled `ComputeEnvironment` enum.
    pub compute_environments: &'static [&'static str],
    /// Whether the catalog publishes this type as one a federated catalog can query.
    pub supports_catalog_federation: bool,
    /// Whether the catalog publishes this type as one whose traffic may be routed through a
    /// proxy of the caller's.
    pub supports_custom_http_proxy: bool,
    /// Whether the catalog publishes this type as one the service authorizes itself, which is
    /// what a connection carrying no credentials of its own is reached under.
    pub supports_service_managed_authorization: bool,
    /// Whether the catalog publishes this type as one whose connector RETRIEVES the resources
    /// of its source — enumerates the entities reachable through it, rather than reading the
    /// one entity a job names — which a LISTING's brief publishes for every type it lists
    /// ([`listed_capabilities`](super::listed_capabilities)). This service holds a route to no
    /// connector's resources, so the catalog records every connector it ships as retrieving
    /// none.
    pub supports_resource_retrieval: bool,
    /// Whether the catalog publishes this type as a REST INTEGRATION — a connector reached by
    /// calling a provider's own API with the key that provider issues
    /// ([`published_rest_connectors`](super::published_rest_connectors)) — which is what
    /// decides the two members such a read answers differently from every other: the
    /// authentication the CONNECTOR declares, which this kind of connector publishes, and the
    /// per-compute-environment configuration, which it publishes none of.
    pub rest_integration: bool,
}

impl ConnectionTypeEntry {
    /// The same row, published as a type a FEDERATED CATALOG can query.
    const fn federated(mut self) -> Self {
        self.supports_catalog_federation = true;
        self
    }

    /// The same row, published as a type the SERVICE ITSELF authorizes: a connection of it
    /// carries no credentials of its own, so the identity the caller's credentials speak for
    /// is what reaches the source.
    const fn service_managed(mut self) -> Self {
        self.supports_service_managed_authorization = true;
        self
    }
}

/// The catalog entry of `connection_type`, or `None` when the service serves no such
/// connection type.
pub fn connection_type_entry(connection_type: &str) -> Option<&'static ConnectionTypeEntry> {
    CONNECTION_TYPE_CATALOG
        .iter()
        .find(|entry| entry.connection_type == connection_type)
}

/// One row per connection type the service serves: the connectors the catalog publishes with a
/// publication of their own ([`CATALOGUED_CONNECTORS`]), and the ones it publishes as REST
/// integrations ([`PUBLISHED_REST_CONNECTORS`]), which carry one row each built the same way.
pub const CONNECTION_TYPE_CATALOG: &[ConnectionTypeEntry] = &SERVED_CONNECTION_TYPES;

/// The rows themselves, merged once at compile time: the catalogued connectors as the table
/// below writes them out, then one row per REST integration. Held as a `static` because the
/// merged table is larger than a `const` is meant to be inlined at each use.
static SERVED_CONNECTION_TYPES: [ConnectionTypeEntry; SERVED_CONNECTION_TYPE_COUNT] =
    served_connection_types();

/// How many rows that is.
const SERVED_CONNECTION_TYPE_COUNT: usize =
    CATALOGUED_CONNECTORS.len() + PUBLISHED_REST_CONNECTORS.len();

/// Builds those rows. A REST integration is published by the protocol its connector speaks, so
/// every one of them is published the same way and its row is composed from its name alone
/// ([`rest_connector`]).
const fn served_connection_types() -> [ConnectionTypeEntry; SERVED_CONNECTION_TYPE_COUNT] {
    let mut rows = [CATALOGUED_CONNECTORS[0]; SERVED_CONNECTION_TYPE_COUNT];
    let mut catalogued = 0;
    while catalogued < CATALOGUED_CONNECTORS.len() {
        rows[catalogued] = CATALOGUED_CONNECTORS[catalogued];
        catalogued += 1;
    }
    let mut published = 0;
    while published < PUBLISHED_REST_CONNECTORS.len() {
        rows[CATALOGUED_CONNECTORS.len() + published] =
            rest_connector(PUBLISHED_REST_CONNECTORS[published]);
        published += 1;
    }
    rows
}

/// One row per connection type the service publishes a CATALOGUE ENTRY of its own for, in the
/// order the modelled `ConnectionType` enum declares them.
const CATALOGUED_CONNECTORS: &[ConnectionTypeEntry] = &[
    entry(
        "JDBC",
        ConnectionFamily::GenericJdbc,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "SFTP",
        ConnectionFamily::FileTransfer,
        CONNECTOR_VENDOR_SELF,
        FILE_TRANSFER,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "MONGODB",
        ConnectionFamily::DocumentStore,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "KAFKA",
        ConnectionFamily::Stream,
        CONNECTOR_VENDOR_SELF,
        STREAM,
        DRIVER_SUPPLIED,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "NETWORK",
        ConnectionFamily::Network,
        CONNECTOR_VENDOR_SELF,
        NETWORK_PATH,
        NO_CREDENTIALS,
        NO_DATA_OPERATION,
        SPARK,
    ),
    entry(
        "MARKETPLACE",
        ConnectionFamily::Connector,
        CONNECTOR_VENDOR_SELF,
        SUBSCRIBED_CONNECTOR,
        DRIVER_SUPPLIED,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "CUSTOM",
        ConnectionFamily::Connector,
        CONNECTOR_VENDOR_SELF,
        SUBSCRIBED_CONNECTOR,
        DRIVER_SUPPLIED,
        READ_AND_WRITE,
        SPARK,
    )
    .service_managed(),
    entry(
        "SALESFORCE",
        ConnectionFamily::RestSource,
        "SALESFORCE",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "VIEW_VALIDATION_REDSHIFT",
        ConnectionFamily::ViewValidationRedshift,
        CONNECTOR_VENDOR_SELF,
        VIEW_VALIDATION,
        BASIC_OR_IAM,
        READ_ONLY,
        NO_COMPUTE_ENVIRONMENT,
    )
    .service_managed(),
    entry(
        "VIEW_VALIDATION_ATHENA",
        ConnectionFamily::ViewValidationAthena,
        CONNECTOR_VENDOR_SELF,
        VIEW_VALIDATION,
        IAM_ONLY,
        READ_ONLY,
        ATHENA,
    )
    .federated()
    .service_managed(),
    entry(
        "GOOGLEADS",
        ConnectionFamily::RestSource,
        "GOOGLEADS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "GOOGLESHEETS",
        ConnectionFamily::RestSource,
        "GOOGLESHEETS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "GOOGLEANALYTICS4",
        ConnectionFamily::RestSource,
        "GOOGLEANALYTICS4",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: the platform publishes the vendor's own authorization server FIRST and the
        // instance's own user name and password after it.
        "SERVICENOW",
        ConnectionFamily::RestSource,
        "SERVICENOW",
        SAAS,
        OAUTH2_OR_BASIC,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MARKETO",
        ConnectionFamily::RestSource,
        "MARKETO",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: an application server reached either through the vendor's own
        // authorization server or in the connector's OWN logon mode, whose credential keys
        // the connector itself defines ([`CONNECTOR_PROFILES`]).
        "SAPODATA",
        ConnectionFamily::RestSource,
        "SAPODATA",
        SAAS,
        OAUTH2_OR_API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: the support platform is published as reached through the vendor's own
        // authorization server ALONE — the account's own user name and password reach its API
        // but no connection of this type is created with them.
        "ZENDESK",
        ConnectionFamily::RestSource,
        "ZENDESK",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded beside it and published the same way: the issue tracker is reached through
        // its vendor's authorization server alone.
        "JIRACLOUD",
        ConnectionFamily::RestSource,
        "JIRACLOUD",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "NETSUITEERP",
        ConnectionFamily::RestSource,
        "NETSUITEERP",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "HUBSPOT",
        ConnectionFamily::RestSource,
        "HUBSPOT",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "FACEBOOKADS",
        ConnectionFamily::RestSource,
        "FACEBOOKADS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "INSTAGRAMADS",
        ConnectionFamily::RestSource,
        "INSTAGRAMADS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ZOHOCRM",
        ConnectionFamily::RestSource,
        "ZOHOCRM",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SALESFORCEPARDOT",
        ConnectionFamily::RestSource,
        "SALESFORCEPARDOT",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SALESFORCEMARKETINGCLOUD",
        ConnectionFamily::RestSource,
        "SALESFORCEMARKETINGCLOUD",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ADOBEANALYTICS",
        ConnectionFamily::RestSource,
        "ADOBEANALYTICS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SLACK",
        ConnectionFamily::RestSource,
        "SLACK",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "LINKEDIN",
        ConnectionFamily::RestSource,
        "LINKEDIN",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MIXPANEL",
        ConnectionFamily::RestSource,
        "MIXPANEL",
        SAAS,
        BASIC_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ASANA",
        ConnectionFamily::RestSource,
        "ASANA",
        SAAS,
        OAUTH2_OR_API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: reached with the secret API key the vendor issues the account, presented as
        // a bearer token under the key the connector itself defines, rather than with an
        // account's user name and password.
        "STRIPE",
        ConnectionFamily::RestSource,
        "STRIPE",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SMARTSHEET",
        ConnectionFamily::RestSource,
        "SMARTSHEET",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DATADOG",
        ConnectionFamily::RestSource,
        "DATADOG",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: reached with the consumer key and secret of a REST API key pair of the
        // store, whose keys the connector itself defines, rather than with an account's user
        // name and password.
        "WOOCOMMERCE",
        ConnectionFamily::RestSource,
        "WOOCOMMERCE",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "INTERCOM",
        ConnectionFamily::RestSource,
        "INTERCOM",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SNAPCHATADS",
        ConnectionFamily::RestSource,
        "SNAPCHATADS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "PAYPAL",
        ConnectionFamily::RestSource,
        "PAYPAL",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "QUICKBOOKS",
        ConnectionFamily::RestSource,
        "QUICKBOOKS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "FACEBOOKPAGEINSIGHTS",
        ConnectionFamily::RestSource,
        "FACEBOOKPAGEINSIGHTS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: reached with the API key the account issues for its own instance, whose key
        // the connector itself defines, rather than with an account's user name and password.
        "FRESHDESK",
        ConnectionFamily::RestSource,
        "FRESHDESK",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: reached with the account id and token the connector itself defines the
        // keys of, rather than with an account's user name and password.
        "TWILIO",
        ConnectionFamily::RestSource,
        "TWILIO",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DOCUSIGNMONITOR",
        ConnectionFamily::RestSource,
        "DOCUSIGNMONITOR",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "FRESHSALES",
        ConnectionFamily::RestSource,
        "FRESHSALES",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ZOOM",
        ConnectionFamily::RestSource,
        "ZOOM",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "GOOGLESEARCHCONSOLE",
        ConnectionFamily::RestSource,
        "GOOGLESEARCHCONSOLE",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SALESFORCECOMMERCECLOUD",
        ConnectionFamily::RestSource,
        "SALESFORCECOMMERCECLOUD",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SAPCONCUR",
        ConnectionFamily::RestSource,
        "SAPCONCUR",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DYNATRACE",
        ConnectionFamily::RestSource,
        "DYNATRACE",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MICROSOFTDYNAMIC365FINANCEANDOPS",
        ConnectionFamily::RestSource,
        "MICROSOFTDYNAMIC365FINANCEANDOPS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MICROSOFTTEAMS",
        ConnectionFamily::RestSource,
        "MICROSOFTTEAMS",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "BLACKBAUDRAISEREDGENXT",
        ConnectionFamily::RestSource,
        "BLACKBAUDRAISEREDGENXT",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MAILCHIMP",
        ConnectionFamily::RestSource,
        "MAILCHIMP",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "GITLAB",
        ConnectionFamily::RestSource,
        "GITLAB",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "PENDO",
        ConnectionFamily::RestSource,
        "PENDO",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "PRODUCTBOARD",
        ConnectionFamily::RestSource,
        "PRODUCTBOARD",
        SAAS,
        OAUTH2_OR_API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "CIRCLECI",
        ConnectionFamily::RestSource,
        "CIRCLECI",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // The modelled `ConnectionType` enum declares this spelling BESIDE `PIPEDRIVE`, so the
        // catalog records both: the key space of `ConnectionInput$ConnectionType` is what a
        // connection may be created with, and a type a create admits is a type this read
        // describes.
        "PIPEDIVE",
        ConnectionFamily::RestSource,
        "PIPEDIVE",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SENDGRID",
        ConnectionFamily::RestSource,
        "SENDGRID",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: a document store whose connector the service maintains, published under
        // this service's own vendor id and reached with the store's own API token.
        "AZURECOSMOS",
        ConnectionFamily::DocumentStore,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        API_TOKEN,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        // Recorded: the Spark runtime alone, and no federated query — which is why no relational
        // engine is published as supporting one unless the catalog is recorded as publishing it.
        "AZURESQL",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        // Recorded: read through the vendor's own API, yet published as a DATABASE under this
        // service's own vendor id, reached with a vendor API token, written as well as read, and
        // queryable through a federated catalog. The row that shows no member of a brief follows
        // from the way its source is reached.
        "BIGQUERY",
        ConnectionFamily::RestSource,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        API_TOKEN,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        "BLACKBAUD",
        ConnectionFamily::RestSource,
        "BLACKBAUD",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: a relational engine the catalog publishes as a FEDERATED-CATALOG connector
        // rather than a Spark one — queryable through a federated catalog, usable from that one
        // compute environment, and read there rather than written.
        "CLOUDERAHIVE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_ONLY,
        ATHENA,
    )
    .federated(),
    entry(
        // Recorded beside `CLOUDERAHIVE` and published the same way.
        "CLOUDERAIMPALA",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_ONLY,
        ATHENA,
    )
    .federated(),
    entry(
        // Recorded: the service's own observability stores are published as queryable through a
        // FEDERATED CATALOG beside the Spark runtime, exactly as the other services of this
        // cloud the catalog ships a federated connector for are (`DYNAMODB`'s row).
        "CLOUDWATCH",
        ConnectionFamily::AwsService,
        CONNECTOR_VENDOR_SELF,
        AWS_SERVICE,
        IAM_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated()
    .service_managed(),
    entry(
        "CLOUDWATCHMETRICS",
        ConnectionFamily::AwsService,
        CONNECTOR_VENDOR_SELF,
        AWS_SERVICE,
        IAM_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated()
    .service_managed(),
    entry(
        "CMDB",
        ConnectionFamily::RestSource,
        "CMDB",
        SAAS,
        BASIC_OR_OAUTH2,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "DATALAKEGEN2",
        ConnectionFamily::RestSource,
        "DATALAKEGEN2",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: the engines of this vendor are published BOTH as a Spark connector and as
        // ones a federated catalog can query, exactly as the other engines this service ships
        // both a driver and a federated connector for are (`MYSQL`'s row).
        "DB2",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        "DB2AS400",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        // Recorded: the document store is published as queryable through a federated catalog
        // beside the Spark runtime that reads it, as `MONGODB`'s row is — and a connection of
        // it may be created with the caller's own identity as well as with an account of the
        // store, which is what this row records as the authentication it admits.
        "DOCUMENTDB",
        ConnectionFamily::DocumentStore,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_OR_IAM,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        "DOMO",
        ConnectionFamily::RestSource,
        "DOMO",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: the store is published as queryable through a FEDERATED CATALOG beside the
        // Spark runtime — the catalog ships a connector for it in both — and the service
        // authorizes a connection of it itself, since it carries the caller's own identity.
        "DYNAMODB",
        ConnectionFamily::AwsService,
        CONNECTOR_VENDOR_SELF,
        AWS_SERVICE,
        IAM_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated()
    .service_managed(),
    entry(
        // Recorded: the object store of a vendor whose other stores this service reaches with a
        // service-account key is reached the same way — with the key its connector is given,
        // whose key the connector itself defines ([`CONNECTOR_PROFILES`]).
        "GOOGLECLOUDSTORAGE",
        ConnectionFamily::RestSource,
        "GOOGLECLOUDSTORAGE",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "HBASE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "KUSTOMER",
        ConnectionFamily::RestSource,
        "KUSTOMER",
        SAAS,
        API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MICROSOFTDYNAMICS365CRM",
        ConnectionFamily::RestSource,
        "MICROSOFTDYNAMICS365CRM",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "MONDAY",
        ConnectionFamily::RestSource,
        "MONDAY",
        SAAS,
        OAUTH2_OR_API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: the engines the catalog publishes BOTH as a Spark connector and as ones a
        // federated catalog can query, whose own compute-environment rows configure each
        // runtime ([`FEDERATED_JDBC_ENVIRONMENTS`]).
        "MYSQL",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        // Recorded: the identity provider is reached either through its own authorization
        // server or with an API token the organization issues, whichever the caller holds.
        "OKTA",
        ConnectionFamily::RestSource,
        "OKTA",
        SAAS,
        OAUTH2_OR_API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: the search engine is published as a STORE this service reaches with
        // connectors of its own — one the Spark runtime loads and one a federated catalog
        // queries it through — which a job both reads and writes.
        "OPENSEARCH",
        ConnectionFamily::RestSource,
        "OPENSEARCH",
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        "ORACLE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        "PIPEDRIVE",
        ConnectionFamily::RestSource,
        "PIPEDRIVE",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: the engine runs a job's SQL either as a database user of its own — which is
        // why a connection of it names that user ([`FEDERATED_WAREHOUSE_PROPERTIES`]) — or as
        // the identity the caller's credentials speak for, the same pair the other engine whose
        // connection carries a database user is published with.
        "POSTGRESQL",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_OR_IAM,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        "SAPHANA",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        // Recorded: the engine is published BOTH as a Spark connector and as one a federated
        // catalog can query, exactly as the other engines this service ships both a driver and a
        // federated connector for are (`MYSQL`'s row).
        "SQLSERVER",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        // Recorded beside `SQLSERVER`'s row and published the same way: the engine of the same
        // vendor this service ships both a runtime driver and a federated-catalog connector for.
        "SYNAPSE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        "TERADATA",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        "TERADATANOS",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        // Recorded: the time-series store of this cloud is published as queryable through a
        // federated catalog beside the Spark runtime; see `CLOUDWATCH`'s row.
        "TIMESTREAM",
        ConnectionFamily::AwsService,
        CONNECTOR_VENDOR_SELF,
        AWS_SERVICE,
        IAM_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated()
    .service_managed(),
    entry(
        "TPCDS",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    entry(
        // Recorded: an engine the catalog publishes BOTH as a Spark connector and as one a
        // federated catalog can query, which is what its own compute-environment rows
        // configure ([`EXPORTING_WAREHOUSE_ENVIRONMENTS`]).
        "VERTICA",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    // The connectors reaching an application or a model provider over the vendor's own API
    // with a key or a token the vendor issues, rather than through an authorization server:
    // the catalog publishes each of them by the PROTOCOL its connector speaks, as it publishes
    // every other connector reached that way ([`provider_key_application`]) — and each is
    // reached with the credential kind the vendor's API takes, which is a vendor API token for
    // the four whose key is sent as one and an account's own key pair for the one whose API
    // takes it as a user name and password ([`CONNECTOR_PROFILES`](super::CONNECTOR_PROFILES)
    // records the keys each publishes).
    provider_key_application("ADYEN", API_TOKEN),
    provider_key_application("AIRSHIP", API_TOKEN),
    // Reached with the account's own API key and secret key, which that product's API takes as
    // a user name and a password.
    provider_key_application("AMPLITUDE", BASIC_ONLY),
    provider_key_application("ANTHROPIC", API_TOKEN),
    provider_key_application("APOLLO", API_TOKEN),
    // The LAKEHOUSE and TABLE-CATALOG connectors, whose names the snapshot's own
    // `ConnectionType` enum was taken before the service published: each is a connector the
    // service offers, so a create may name it and this read describes it, and the overlay
    // restates the enum with these values beside the snapshot's
    // (`smithy-model/LOCAL-ADDITIONS.md`).
    //
    // Source: the sibling `com.amazonaws.datazone` model's `GlueConnectionType` enum — the Glue
    // connection type a connection of that service is backed by — which names
    // `DATABRICKSICEBERGRESTCATALOG`, `ICEBERGRESTCATALOG`, `REDSHIFT`, `SNOWFLAKE`,
    // `SNOWFLAKEICEBERGRESTCATALOG`, `WORKDAYICEBERGRESTCATALOG` and `WORKDAYLDQ`, and whose
    // `ConnectionType` enum names `DATABRICKS` beside them.
    //
    // Each engine and table catalog is published the way the recorded catalog publishes a store
    // whose connector THIS SERVICE maintains (`BIGQUERY`'s row): under this service's own vendor
    // id, filed as a DATABASE, and run by the Spark runtime with no federated query and no proxy
    // of the caller's, because a capability no recorded brief publishes for it is one the
    // connector may not have. The Workday query API is read through the vendor's own API, so it
    // is published as the application it is, under the id its connector is published as.
    entry(
        // Recorded: reached through the vendor's own authorization server, whose token endpoint
        // is addressed on the workspace the connection names ([`CONNECTOR_PROFILES`]).
        "DATABRICKS",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        OAUTH2_ONLY,
        READ_AND_WRITE,
        SPARK,
    ),
    // The table catalogs read over the Iceberg REST protocol: each is reached either through its
    // vendor's authorization server or with a bearer token that vendor issues, and what a job
    // does with the catalog is read the tables it publishes.
    entry(
        "DATABRICKSICEBERGRESTCATALOG",
        ConnectionFamily::RestSource,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        OAUTH2_OR_API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "ICEBERGRESTCATALOG",
        ConnectionFamily::RestSource,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        OAUTH2_OR_API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        "SNOWFLAKEICEBERGRESTCATALOG",
        ConnectionFamily::RestSource,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        OAUTH2_OR_API_TOKEN,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // Recorded: reached through the catalog server's own token exchange alone, which is why
        // this one of the table catalogs publishes no vendor token beside it.
        "WORKDAYICEBERGRESTCATALOG",
        ConnectionFamily::RestSource,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    entry(
        // The warehouse is reached with the KEY PAIR of a warehouse user, through the vendor's
        // authorization server, or with a database account of its own, whichever the caller
        // holds, and a FEDERATED CATALOG queries it too — by exporting a queried result set,
        // which is what the federated engine's own environment is configured with
        // ([`EXPORTING_WAREHOUSE_SF_ENVIRONMENTS`]).
        "SNOWFLAKE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        KEY_PAIR_OAUTH2_OR_BASIC,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated(),
    entry(
        // Amazon Redshift runs a job's SQL either as a database user or as the identity the
        // caller's credentials speak for, which is the pair the view validation of the same
        // engine is published with too. A FEDERATED QUERY reaches the warehouse as a database
        // user alone, which is what that environment's own row publishes
        // ([`FEDERATED_WAREHOUSE_ENVIRONMENTS`]).
        "REDSHIFT",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_OR_IAM,
        READ_AND_WRITE,
        SPARK_AND_ATHENA,
    )
    .federated()
    .service_managed(),
    entry(
        "WORKDAYLDQ",
        ConnectionFamily::RestSource,
        "WORKDAYLDQ",
        SAAS,
        OAUTH2_ONLY,
        READ_ONLY,
        SPARK,
    ),
    // The stores a FEDERATED CATALOG queries through a connector of this service's own, whose
    // names the snapshot's own `ConnectionType` enum was taken before the service published
    // them: a third Hive engine beside the two the catalog already publishes, the managed
    // record stream, the graph store and the key-value store. Each is published the way the
    // recorded catalog publishes a store whose connector THIS SERVICE maintains — under this
    // service's own vendor id and filed by the kind of source it reaches — and is published for
    // every runtime the service ships a connector of it for, the federated query among them,
    // which is what its own compute-environment row configures
    // ([`FEDERATED_QUERY_ENVIRONMENTS`]). A federated query READS the source it reaches, and
    // nothing writes through such a connector, so each is published for the read alone.
    entry(
        "HORTONWORKSHIVE",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_ONLY,
        SPARK_PYTHON_AND_ATHENA,
    )
    .federated(),
    entry(
        // The managed stream is reached with the credentials its own connector is configured
        // with, the caller's identity among them, so the service authorizes the connection
        // exactly as it does for the stream the catalog already publishes.
        "MSK",
        ConnectionFamily::Stream,
        CONNECTOR_VENDOR_SELF,
        STREAM,
        DRIVER_SUPPLIED,
        READ_ONLY,
        SPARK_PYTHON_AND_ATHENA,
    )
    .federated()
    .service_managed(),
    entry(
        // The graph store is reached at the endpoint of its cluster with the identity the
        // caller's credentials speak for, so a connection of it carries none of its own.
        "NEPTUNE",
        ConnectionFamily::DocumentStore,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        IAM_ONLY,
        READ_ONLY,
        SPARK_PYTHON_AND_ATHENA,
    )
    .federated()
    .service_managed(),
    entry(
        // The key-value store is reached by host and port like an engine of the same shape,
        // with the account's own credentials.
        "REDIS",
        ConnectionFamily::Relational,
        CONNECTOR_VENDOR_SELF,
        DATABASE,
        BASIC_ONLY,
        READ_ONLY,
        SPARK_PYTHON_AND_ATHENA,
    )
    .federated(),
];

/// One catalog row, written out so the table above reads as data: the published values of the
/// type, with the three capability flags published as `false` until the row says otherwise
/// ([`ConnectionTypeEntry::federated`], [`ConnectionTypeEntry::service_managed`]) — no recorded
/// brief publishes a proxy of the caller's for any type, so no row raises that one.
const fn entry(
    connection_type: &'static str,
    family: ConnectionFamily,
    vendor: &'static str,
    categories: &'static [&'static str],
    authentication_types: &'static [&'static str],
    data_operations: &'static [&'static str],
    compute_environments: &'static [&'static str],
) -> ConnectionTypeEntry {
    ConnectionTypeEntry {
        connection_type,
        family,
        vendor: Some(vendor),
        categories,
        authentication_types,
        data_operations,
        compute_environments,
        supports_catalog_federation: false,
        supports_custom_http_proxy: false,
        supports_service_managed_authorization: false,
        supports_resource_retrieval: false,
        rest_integration: false,
    }
}

/// The row of an application the catalog publishes by the PROTOCOL its connector speaks while
/// recording the credential its own provider issues: filed under the protocol token and
/// published under no vendor id of its own, exactly as every other connector reached that way
/// is ([`rest_connector`]), read and not written, and run by the Spark runtime that loads its
/// connector — but reached with the authentication types the provider's own API takes, which
/// the catalog records per connector rather than reading them off the row's shape.
///
/// Such a row IS published as a REST integration: which credential a provider's API takes says
/// nothing about how the catalog publishes the connector, so the document a read of it answers
/// is the one every connector published by its protocol answers — the credential keys written as
/// the keys spell them, the stored secret under that kind of connector's own label and form, and
/// the authentication the connector itself declares beside the descriptors composed from it. The
/// per-connector detail of its credentials is still the connector's own catalog
/// ([`CONNECTOR_PROFILES`](super::CONNECTOR_PROFILES) records its credential keys), which is
/// published over the shared descriptors as every other row's is.
const fn provider_key_application(
    connection_type: &'static str,
    authentication_types: &'static [&'static str],
) -> ConnectionTypeEntry {
    ConnectionTypeEntry {
        connection_type,
        family: ConnectionFamily::RestSource,
        vendor: None,
        categories: REST_INTEGRATION,
        authentication_types,
        data_operations: READ_ONLY,
        compute_environments: SPARK,
        supports_catalog_federation: false,
        supports_custom_http_proxy: false,
        supports_service_managed_authorization: false,
        supports_resource_retrieval: false,
        rest_integration: true,
    }
}

/// The row of a connector the catalog publishes as a REST INTEGRATION: an application read by
/// calling the provider's own API with the key that provider issues
/// ([`published_rest_connectors`](super::published_rest_connectors) states what such a read
/// answers). The publication follows the PROTOCOL rather than the product, so every row is
/// composed the same way from the type's own name: filed under the protocol token, reached
/// with the credential key the connector defines, read and not written, run by the Spark
/// runtime that loads its connector, and published under no vendor id of its own.
const fn rest_connector(connection_type: &'static str) -> ConnectionTypeEntry {
    ConnectionTypeEntry {
        connection_type,
        family: ConnectionFamily::RestSource,
        vendor: None,
        categories: REST_INTEGRATION,
        authentication_types: rest_connector_authentication_types(connection_type),
        data_operations: READ_ONLY,
        compute_environments: SPARK,
        supports_catalog_federation: false,
        supports_custom_http_proxy: false,
        supports_service_managed_authorization: false,
        supports_resource_retrieval: false,
        rest_integration: true,
    }
}

/// The authentication types a connection of such a type may be created with: the connector is
/// reached by calling the provider's own API, and WHICH credential that API takes is the
/// connector's own published data — a connector whose row records the endpoints of the
/// provider's own authorization server is authorized through that server
/// ([`authorized_through_the_providers_server`](super::provider_api_connectors::authorized_through_the_providers_server)),
/// one whose provider's API takes an ACCOUNT's own user name and password is reached with those
/// ([`rest_connector_takes_account_credentials`](super::rest_connector_takes_account_credentials)),
/// and every other is reached with the key its provider issued, whose keys the connector itself
/// defines.
///
/// A provider whose API takes EITHER is published with both: a row recording that server's
/// endpoints AND a credential key of its own
/// ([`takes_a_key_the_provider_issued`](super::provider_api_connectors::takes_a_key_the_provider_issued))
/// is a connector a caller authorizes through the provider or reaches with the key it was
/// issued, whichever it holds, so a create of such a connection may state either — exactly as a
/// connector the catalog publishes under its own vendor id and records both for is published
/// ([`OAUTH2_OR_API_TOKEN`]).
const fn rest_connector_authentication_types(
    connection_type: &'static str,
) -> &'static [&'static str] {
    if super::provider_api_connectors::authorized_through_the_providers_server(connection_type) {
        if super::provider_api_connectors::takes_a_key_the_provider_issued(connection_type) {
            return OAUTH2_OR_API_TOKEN;
        }
        return OAUTH2_ONLY;
    }
    if super::rest_connector_takes_account_credentials(connection_type) {
        return BASIC_ONLY;
    }
    API_TOKEN
}
