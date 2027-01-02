// SPDX-License-Identifier: CC0-1.0

//! What a read of ONE connection type answers for the connectors whose own catalog this
//! service records, and the members every such read words the same way.
//!
//! The rule under test: `DescribeConnectionType` is a read of the catalog entry recorded for
//! THAT connection type, so what it answers is that connector's own content — the keys its
//! create properties are addressed by and the positions they are presented at, what the
//! provider calls each half of an account's own credential, the values an option admits and
//! the value it takes when none is stated, the form a value is written in, and what each
//! compute environment's own driver calls the connection's properties — while the members the
//! catalog publishes for every connector carry the one wording it publishes for them: the
//! stored secret is labelled as the ARN of a secret of this cloud's own secret manager and
//! presented at the position the catalog states, and an account's own credentials are
//! published under the word that kind of authentication is named by.
//!
//! The rows differ along what the rule generalises over: which connector is read, how it
//! reaches its source (a relational engine, a document store, a search engine, an application
//! read over its vendor's API), which member of the answer the content is published in, and how
//! many compute environments the connector's own catalog records a configuration for. None of
//! the connectors a row reads is answered from the descriptors every connector reached the same
//! way carries, which the contrast row of each table is what shows.
//!
//! The members read (`ConnectionProperties`, `ConnectionOptions`,
//! `AuthenticationConfiguration`, `ComputeEnvironmentConfigurations`,
//! `AthenaConnectionProperties`, `PythonConnectionProperties`, `SparkConnectionProperties`,
//! `Capabilities`) and the per-property fields (`Name`, `Order`, `Required`, `DisplayName`,
//! `DefaultValue`, `AllowedValues`, `Validations`) are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,ComputeEnvironmentConfiguration")`).

use std::collections::BTreeSet;

use fancy_regex::Regex;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_type_connector_published_members::{published_label, published_wording};
use crate::wire::{emulator, ok, string_list};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The keys of one map member of the answer, or the empty set where the member is absent.
fn keys_of(body: &Value, member: &str) -> BTreeSet<String> {
    body.get(member)
        .and_then(Value::as_object)
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default()
}

/// One connector whose own create properties a row reads: the keys its catalog publishes, in
/// the order it presents them, and a key no connector of its kind publishes.
struct PropertyRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The keys the connector's own catalog publishes, in the order they are presented: the
    /// first is presented at position 1.
    published: &'static [&'static str],
    /// The keys the read must NOT publish: a value this connector states under a key of its
    /// own is published once, under that key.
    absent: &'static [&'static str],
}

/// One row per kind of connector whose own create properties the catalog records: two engines
/// this service reaches through its own JDBC driver, the warehouse that runs a job's SQL as a
/// database user of its own, a document store, a search engine, a collaboration platform
/// authorized against a tenant, and an identity provider whose keys its provider names itself.
const PROPERTY_ROWS: &[PropertyRow] = &[
    PropertyRow {
        case: "an engine reached through this service's own JDBC driver",
        connection_type: "MYSQL",
        published: &[
            "HOST",
            "PORT",
            "DATABASE",
            "ENFORCE_SSL",
            "JDBC_PARAMS",
            "CATALOG_CASING_FILTER",
        ],
        absent: &["JDBC_ENFORCE_SSL", "DB_USER"],
    },
    PropertyRow {
        case: "a second engine reached the same way",
        connection_type: "ORACLE",
        published: &[
            "HOST",
            "PORT",
            "DATABASE",
            "ENFORCE_SSL",
            "JDBC_PARAMS",
            "CATALOG_CASING_FILTER",
        ],
        absent: &["JDBC_ENFORCE_SSL", "DB_USER"],
    },
    PropertyRow {
        case: "a warehouse that runs a job's SQL as a database user of its own",
        connection_type: "REDSHIFT",
        published: &[
            "HOST",
            "PORT",
            "DATABASE",
            "DB_USER",
            "ENFORCE_SSL",
            "JDBC_PARAMS",
            "CATALOG_CASING_FILTER",
        ],
        absent: &["JDBC_ENFORCE_SSL"],
    },
    PropertyRow {
        case: "a document store, which states the database its credentials are checked against",
        connection_type: "MONGODB",
        published: &[
            "HOST",
            "PORT",
            "AUTHENTICATION_DATABASE",
            "ENFORCE_SSL",
            "JDBC_PARAMS",
        ],
        absent: &["CATALOG_CASING_FILTER", "DB_USER"],
    },
    PropertyRow {
        case: "a search engine addressed by the endpoint of its domain",
        connection_type: "OPENSEARCH",
        published: &["DOMAIN_ENDPOINT"],
        absent: &["HOST", "PORT"],
    },
    PropertyRow {
        case: "a collaboration platform authorized against a tenant of the provider",
        connection_type: "MICROSOFTTEAMS",
        published: &["TENANT_ID"],
        absent: &["SUBDOMAIN", "INSTANCE_URL"],
    },
    PropertyRow {
        case: "an identity provider whose keys the provider names itself",
        connection_type: "OKTA",
        published: &["yourOktaSubdomain", "oktaDomain"],
        absent: &["SUBDOMAIN", "DOMAIN_URL"],
    },
    PropertyRow {
        case: "an engine the catalog records no create properties of its own for",
        connection_type: "AZURESQL",
        published: &[],
        absent: &["ENFORCE_SSL", "JDBC_PARAMS", "CATALOG_CASING_FILTER"],
    },
];

/// Each connector's create properties are the ones ITS OWN catalog records, published under the
/// keys that catalog addresses them by and at the positions it presents them at — so a value a
/// connector states under a key of its own is published once, and a connector the catalog
/// records none for is answered with what every connector reached the same way states.
#[tokio::test]
async fn a_connectors_create_properties_are_its_own_catalogs() {
    let router = emulator();

    for row in PROPERTY_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let properties = &read["ConnectionProperties"];
        for (position, key) in row.published.iter().enumerate() {
            let descriptor = &properties[*key];
            assert_eq!(
                descriptor.get("Name").and_then(Value::as_str),
                Some(*key),
                "case {case:?}: {} publishes {key}, got {properties}",
                row.connection_type
            );
            assert_eq!(
                descriptor.get("Order").and_then(Value::as_i64),
                i64::try_from(position + 1).ok(),
                "case {case:?}: {key} is presented at position {}, got {descriptor}",
                position + 1
            );
            assert!(
                descriptor
                    .get("Description")
                    .and_then(Value::as_str)
                    .is_some_and(|prose| !prose.is_empty()),
                "case {case:?}: {key} is published with what its value is, got {descriptor}"
            );
        }
        for key in row.absent {
            assert!(
                properties.get(*key).is_none(),
                "case {case:?}: {} publishes no {key}, got {properties}",
                row.connection_type
            );
        }
    }
}

/// One connector whose per-compute-environment configuration a row reads.
struct EnvironmentRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The compute environments the type is published as usable from, which are the ones it
    /// answers a configuration for.
    configured: &'static [&'static str],
    /// The keys the Spark runtime's own property map is keyed by.
    spark_properties: &'static [&'static str],
    /// The keys the Python shell runtime's own property map is keyed by, which the catalog
    /// records per connector whether or not the type is published as usable from it.
    python_properties: &'static [&'static str],
    /// The keys the federated catalog's own property map is keyed by, where the connector's
    /// catalog records that environment.
    athena_properties: &'static [&'static str],
    /// Options the environment's own driver takes that the type's own option set does not
    /// state, with the environment each belongs to.
    environment_options: &'static [(&'static str, &'static str)],
}

/// One row per shape of per-environment catalog: an engine both Glue runtimes reach through one
/// driver and a federated catalog queries, a document store reached by its driver's own
/// connection string, a search engine whose runtimes take their own options, and a connector
/// whose properties every runtime addresses as the create does.
const ENVIRONMENT_ROWS: &[EnvironmentRow] = &[
    EnvironmentRow {
        case: "an engine both runtimes reach through one driver, queried by a federated catalog",
        connection_type: "POSTGRESQL",
        configured: &["SPARK", "ATHENA"],
        spark_properties: &["JDBC_CONNECTION_URL", "JDBC_ENFORCE_SSL"],
        python_properties: &["JDBC_CONNECTION_URL", "JDBC_ENFORCE_SSL"],
        athena_properties: &[
            "spill_bucket",
            "spill_prefix",
            "spill_kms_key_id",
            "disable_spill_encryption",
            // The connector a federated query reads a DATABASE through takes its own
            // parameters beside the framework's spill.
            "database_version",
            "default_scale",
            "is_fips_enabled",
        ],
        environment_options: &[],
    },
    EnvironmentRow {
        case: "a document store reached by its driver's own connection string, queried by a \
               federated catalog",
        connection_type: "DOCUMENTDB",
        configured: &["SPARK", "ATHENA"],
        spark_properties: &["connection.uri"],
        python_properties: &["connection.uri"],
        athena_properties: &[
            "spill_bucket",
            "spill_prefix",
            "spill_kms_key_id",
            "disable_spill_encryption",
            "enable_case_insensitive_match",
        ],
        environment_options: &[],
    },
    EnvironmentRow {
        case: "a search engine whose runtimes take their own options",
        connection_type: "OPENSEARCH",
        configured: &["SPARK", "ATHENA"],
        spark_properties: &[],
        python_properties: &[],
        athena_properties: &[
            "query_timeout_cluster",
            "query_timeout_search",
            "spill_bucket",
            "spill_prefix",
            "disable_spill_encryption",
        ],
        environment_options: &[
            ("SPARK", "opensearch.resource"),
            ("SPARK", "opensearch.query"),
            ("SPARK", "pushdown"),
        ],
    },
    EnvironmentRow {
        case: "a connector whose properties every runtime addresses as the create does",
        connection_type: "SALESFORCE",
        configured: &["SPARK"],
        spark_properties: &[],
        python_properties: &[],
        athena_properties: &[],
        environment_options: &[],
    },
];

/// What a compute environment is configured with is what the DRIVER it loads for that connector
/// names: the keys it calls the connection's properties by — published per connector and per
/// environment, whichever runtimes a job may use the connection from — and the options that
/// driver takes beside the type's own. A connector the catalog records neither for answers no
/// per-environment property map at all.
#[tokio::test]
async fn each_compute_environment_is_configured_from_the_connectors_own_driver() {
    let router = emulator();

    for row in ENVIRONMENT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        assert_eq!(
            keys_of(&read, "ComputeEnvironmentConfigurations"),
            row.configured
                .iter()
                .map(|name| (*name).to_string())
                .collect::<BTreeSet<String>>(),
            "case {case:?}: {} is configured for the environments its own row publishes, got {}",
            row.connection_type,
            read["ComputeEnvironmentConfigurations"]
        );
        for (member, expected) in [
            ("SparkConnectionProperties", row.spark_properties),
            ("PythonConnectionProperties", row.python_properties),
            ("AthenaConnectionProperties", row.athena_properties),
        ] {
            assert_eq!(
                keys_of(&read, member),
                expected
                    .iter()
                    .map(|key| (*key).to_string())
                    .collect::<BTreeSet<String>>(),
                "case {case:?}: {member} is keyed by what that runtime's driver calls the \
                 connection's properties, got {}",
                read[member]
            );
            if expected.is_empty() {
                assert!(
                    read.get(member).is_none(),
                    "case {case:?}: a connector whose catalog records no {member} answers none \
                     rather than an empty map, got {read}"
                );
            }
        }
        for (environment, option) in row.environment_options {
            let configured = keys_of(
                &read["ComputeEnvironmentConfigurations"][*environment],
                "ConnectionOptions",
            );
            assert!(
                configured.contains(*option),
                "case {case:?}: the {environment} driver of {} takes the option {option}, got {}",
                row.connection_type,
                read["ComputeEnvironmentConfigurations"][*environment]
            );
            assert!(
                !keys_of(&read, "ConnectionOptions").contains(*option),
                "case {case:?}: {option} is an option of the {environment} driver alone, got {}",
                read["ConnectionOptions"]
            );
        }
    }
}

/// One connector whose own account of an option or a credential a row reads.
struct WordingRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The member of the answer the descriptor lives in.
    member: &'static str,
    /// The key it is addressed by.
    key: &'static str,
    /// The label the connector's own catalog publishes it under, where it publishes one.
    display_name: Option<&'static str>,
    /// The value it takes when a create states none, where the catalog publishes one.
    default_value: Option<&'static str>,
    /// Whether the catalog publishes the form the value is written in.
    validated: bool,
}

/// One row per kind of member a connector's own account replaces: the two halves of an
/// account's own credential as the provider calls them, the version of a product's API, the
/// entity a job works on, and the scope an access token is asked for — the last two read on
/// several products, because what each of them is, is recorded per connector and not shared.
const WORDING_ROWS: &[WordingRow] = &[
    WordingRow {
        case: "the user name of a service account of the project",
        connection_type: "MIXPANEL",
        member: "BasicAuthenticationProperties",
        key: "USERNAME",
        display_name: Some("Service Account Username"),
        default_value: None,
        validated: false,
    },
    WordingRow {
        case: "the secret of that same service account",
        connection_type: "MIXPANEL",
        member: "BasicAuthenticationProperties",
        key: "PASSWORD",
        display_name: Some("Service Account Secret"),
        default_value: None,
        validated: false,
    },
    WordingRow {
        case: "the version of a product's API, as that product versions it",
        connection_type: "MIXPANEL",
        member: "ConnectionOptions",
        key: "API_VERSION",
        display_name: None,
        default_value: Some("2.0"),
        validated: false,
    },
    WordingRow {
        case: "the version of another product's API",
        connection_type: "PENDO",
        member: "ConnectionOptions",
        key: "API_VERSION",
        display_name: None,
        default_value: Some("v1"),
        validated: false,
    },
    WordingRow {
        case: "the entity of a product a job works on",
        connection_type: "PENDO",
        member: "ConnectionOptions",
        key: "ENTITY_NAME",
        display_name: None,
        default_value: None,
        validated: true,
    },
    WordingRow {
        case: "the scopes a provider's access token is asked for",
        connection_type: "MICROSOFTTEAMS",
        member: "OAuth2Properties",
        key: "Scope",
        // This connector's row records the label the catalog publishes the member under: the
        // name of the member itself, over the label every connector recording none is served.
        display_name: Some("Scope"),
        default_value: Some("offline_access https://graph.microsoft.com/.default"),
        validated: false,
    },
    WordingRow {
        case: "the scopes a support platform's access token is asked for, as that provider \
               names them",
        connection_type: "ZENDESK",
        member: "OAuth2Properties",
        key: "Scope",
        display_name: None,
        default_value: Some("read write"),
        validated: false,
    },
    WordingRow {
        case: "the version of a support platform's API a job reads through",
        connection_type: "ZENDESK",
        member: "ConnectionOptions",
        key: "API_VERSION",
        display_name: None,
        default_value: Some("v2"),
        validated: false,
    },
    WordingRow {
        case: "the scopes an analytics suite's access token is asked for, which that provider \
               separates with commas",
        connection_type: "ADOBEANALYTICS",
        member: "OAuth2Properties",
        key: "Scope",
        display_name: None,
        default_value: Some(
            "openid,read_organizations,additional_info.projectedProductContext,\
             additional_info.job_function",
        ),
        validated: false,
    },
];

/// A member the catalog records a connector's OWN account of is published from that account —
/// the label the provider calls the value, the value it takes when a create states none, and
/// the form it is written in — and not from the descriptor every connector reached the same way
/// carries.
#[tokio::test]
async fn a_connectors_own_account_of_a_member_is_published_for_it() {
    let router = emulator();

    for row in WORDING_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = match row.member {
            "ConnectionOptions" => &read["ConnectionOptions"][row.key],
            member => &read["AuthenticationConfiguration"][member][row.key],
        };
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.key),
            "case {case:?}: {} publishes {} in {}, got {descriptor}",
            row.connection_type,
            row.key,
            row.member
        );
        if let Some(display_name) = row.display_name {
            assert_eq!(
                descriptor.get("DisplayName").and_then(Value::as_str),
                Some(display_name),
                "case {case:?}: the label is the one the catalog records for this connector, got \
                 {descriptor}"
            );
        }
        assert_eq!(
            descriptor.get("DefaultValue").and_then(Value::as_str),
            row.default_value,
            "case {case:?}: the value it takes when a create states none is this connector's, \
             got {descriptor}"
        );
        let validations = descriptor
            .get("Validations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            !validations.is_empty(),
            row.validated,
            "case {case:?}: the form the value is written in is published where the catalog \
             records one, got {descriptor}"
        );
    }
}

/// One value of the port a connection's engine is reached on, and whether the form the catalog
/// publishes for it admits that value: the two ports a TCP endpoint is served on at the bounds
/// of the range, one inside each bound, and the first value past each.
const PORT_FORMS: &[(&str, bool)] = &[
    ("1", true),
    ("2", true),
    ("3306", true),
    ("65534", true),
    ("65535", true),
    ("0", false),
    ("65536", false),
    ("99999", false),
    ("5432 ", false),
    ("mysql", false),
];

/// The port an engine is reached on is published with the form a port is written in, so a
/// client validating a create's value against the published pattern accepts the ports the
/// engine can listen on and no value outside the range.
#[tokio::test]
async fn the_published_port_form_admits_the_ports_an_engine_listens_on() {
    let router = emulator();

    // Two engines reached by their address, one relational and one a document store, so the
    // form follows the property and not the connector.
    for connection_type in ["MYSQL", "MONGODB"] {
        let read = describe(&router, connection_type).await;
        let descriptor = &read["ConnectionProperties"]["PORT"];
        let patterns = string_list(&descriptor["Validations"][0], "Patterns");
        let pattern = Regex::new(patterns.first().map_or("", String::as_str))
            .unwrap_or_else(|error| {
                panic!(
                    "case {connection_type}: the published form must be a pattern, got \
                     {patterns:?} ({error})"
                )
            });
        for (value, admitted) in PORT_FORMS {
            assert_eq!(
                pattern.is_match(value).unwrap_or(false),
                *admitted,
                "case {connection_type}/{value:?}: the published form must {} it, got {:?}",
                if *admitted { "admit" } else { "reject" },
                patterns.first()
            );
        }
    }
}

/// One descriptor of a provider's own endpoint, and the account the catalog publishes of it.
struct EndpointAccountRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The member of the OAuth2 configuration read.
    key: &'static str,
    /// What the catalog publishes the endpoint IS: the connector's own account where its entry
    /// records one, and the account every connector authorized through an OAuth2 authorization
    /// server carries where it records none.
    description: &'static str,
    /// Whether the catalog publishes an ADDRESS for the endpoint at all, which is what makes
    /// that address the value the endpoint takes when a create states none.
    published_by_the_service: bool,
    /// The type the endpoint is published with: the SERVICE's own where the connector's row
    /// publishes an address of the PROVIDER that every account reaches, and the CALLER's where
    /// the row publishes an address on the account's own tenant host — that one is the tenant's
    /// to write, so the published address is the value a create that writes none takes rather
    /// than a value the service supplies whole.
    property_type: &'static str,
}

/// The account every connector whose own entry records none carries for the endpoint the user
/// is sent to.
const SHARED_AUTHORIZATION_ENDPOINT_ACCOUNT: &str =
    "The URL of the provider's authorization server the user is sent to, to issue an \
     authorization code for the AUTHORIZATION_CODE grant.";

/// The rows: three connectors whose entry records its own account of the endpoint the user is
/// sent to — one that names the environment of the product the published address addresses, and
/// two that name the product — and a connector whose entry records no address at all, which
/// carries the shared account and is stated by the create instead.
const ENDPOINT_ACCOUNT_ROWS: &[EndpointAccountRow] = &[
    EndpointAccountRow {
        case: "a support platform whose entry names the environment its address addresses",
        connection_type: "ZENDESK",
        key: "AuthorizationCodeUrl",
        description: "Select an authentication code URL to access Zendesk Production (default \
                      option).",
        published_by_the_service: true,
        // This connector's row records the endpoint as one the CALLER picks: the address is
        // the tenant's own, written over that tenant's key, so the published address is the
        // value a create that picks none takes rather than one the service supplies whole.
        property_type: "USER_INPUT",
    },
    EndpointAccountRow {
        case: "an analytics suite whose entry names the product",
        connection_type: "ADOBEANALYTICS",
        key: "AuthorizationCodeUrl",
        description: "Adobe Analytics auth code URL.",
        published_by_the_service: true,
        property_type: "READ_ONLY",
    },
    EndpointAccountRow {
        case: "a collaboration platform whose entry names the product",
        connection_type: "HUBSPOT",
        key: "AuthorizationCodeUrl",
        description: "HubSpot auth code URL.",
        published_by_the_service: true,
        property_type: "READ_ONLY",
    },
    EndpointAccountRow {
        case: "a connector whose entry records no address of the endpoint",
        connection_type: "DATABRICKS",
        key: "AuthorizationCodeUrl",
        description: SHARED_AUTHORIZATION_ENDPOINT_ACCOUNT,
        published_by_the_service: false,
        property_type: "USER_INPUT",
    },
];

/// What a provider's endpoint IS, is published from the connector's OWN entry where the catalog
/// records one for it, and from the account every connector authorized the same way carries
/// where it records none — so a client reading a connection type learns what THAT provider's
/// endpoint is.
#[tokio::test]
async fn a_connectors_own_account_of_its_providers_endpoint_is_published_for_it() {
    let router = emulator();

    for row in ENDPOINT_ACCOUNT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"][row.key];
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(row.description),
            "case {case:?}: {} publishes its own account of {}, got {descriptor}",
            row.connection_type,
            row.key
        );
        assert_eq!(
            descriptor.get("PropertyType").and_then(Value::as_str),
            Some(row.property_type),
            "case {case:?}: expected the endpoint to be published as {}, got {descriptor}",
            row.property_type
        );
        assert_eq!(
            descriptor
                .get("DefaultValue")
                .and_then(Value::as_str)
                .is_some_and(|address| address.starts_with("https://")),
            row.published_by_the_service,
            "case {case:?}: the address the catalog publishes is the value the endpoint takes \
             when a create states none, and a connector it publishes none for takes no value, \
             got {descriptor}"
        );
    }
}

/// The members every connector's read states, read on connectors reached five different ways.
#[tokio::test]
async fn the_shared_members_carry_the_one_published_wording() {
    let router = emulator();

    for connection_type in ["MYSQL", "MONGODB", "MIXPANEL", "OKTA", "OPENSEARCH"] {
        let read = describe(&router, connection_type).await;
        let secret = &read["AuthenticationConfiguration"]["SecretArn"];
        assert_eq!(
            secret.get("DisplayName").and_then(Value::as_str),
            Some("AWS Secret Manager ARN"),
            "case {connection_type}: the stored secret of a catalogued connector is labelled by \
             what the caller picks — a secret of this cloud, addressed by its ARN — got {secret}"
        );
        assert_eq!(
            secret.get("Order").and_then(Value::as_i64),
            Some(3),
            "case {connection_type}: the stored secret is presented at the position the catalog \
             publishes it at, got {secret}"
        );
        let admitted = read["AuthenticationConfiguration"]["AuthenticationType"]["AllowedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for value in &admitted {
            if value["Value"].as_str() != Some("BASIC") {
                continue;
            }
            // An account's own credentials are published under the WORD that kind is named by,
            // except where the connector's own row records its provider's account of the
            // mechanism, which names it as that account spells it (`MIXPANEL`'s row).
            assert_eq!(
                value.get("DisplayName").and_then(Value::as_str),
                Some(published_label(connection_type, "BASIC").as_str()),
                "case {connection_type}: an account's own credentials are published under the \
                 label the catalog records, got {value}"
            );
            assert_eq!(
                value.get("Description").and_then(Value::as_str),
                Some(published_wording(connection_type, "BASIC")),
                "case {connection_type}: and described by that same word, got {value}"
            );
        }
    }
}

/// The capability document of an engine the catalog ships a federated connector for publishes
/// that federation and the environment it is queried from, which is the same pair the read's
/// own compute-environment configurations answer.
#[tokio::test]
async fn a_federated_engine_publishes_the_catalog_federation_it_is_queried_through() {
    let router = emulator();

    for connection_type in ["MYSQL", "POSTGRESQL", "ORACLE", "REDSHIFT", "OPENSEARCH"] {
        let read = describe(&router, connection_type).await;
        let capabilities = &read["Capabilities"];
        assert_eq!(
            capabilities
                .get("SupportsCatalogFederation")
                .and_then(Value::as_bool),
            Some(true),
            "case {connection_type}: the catalog publishes this engine as one a federated \
             catalog can query, got {capabilities}"
        );
        assert!(
            string_list(capabilities, "SupportedComputeEnvironments")
                .iter()
                .any(|environment| environment == "ATHENA"),
            "case {connection_type}: and publishes the environment it is queried from, got \
             {capabilities}"
        );
        assert!(
            read.get("AthenaConnectionProperties")
                .and_then(Value::as_object)
                .is_some_and(|properties| !properties.is_empty()),
            "case {connection_type}: with the properties that federated query is configured \
             with, got {read}"
        );
    }
}
