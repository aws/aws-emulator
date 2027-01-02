// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the metadata `DescribeConnectionType` publishes for the connectors a
//! FEDERATED CATALOG and the JDBC runtimes reach a source through: the parameters the connector
//! framework itself takes, the parameters the connector of a DATABASE takes beside them, the
//! identity of each compute environment's configuration, the address and ports of a connector
//! reached at a host, and what the catalog states each half of an account's own credential is.
//!
//! The rule under test: every one of these is PUBLISHED CATALOG DATA, answered as the catalog
//! publishes it — the label verbatim, the account of the value in the catalog's own words, the
//! position recorded for the property and the form recorded for it (and no form where the
//! catalog publishes none) — so nothing here is composed from the key, corrected, or rewritten
//! as a sentence about the product.
//!
//! The rows differ along what the rule generalises over: which connector is read (relational
//! engines reached over JDBC, a warehouse reached as a database user, two document stores, a
//! wide-column store, a vendor's warehouse and a SaaS source), which part of the document is
//! read (a compute environment's property map, the compute environment configurations, the
//! create properties, the authentication configuration), and which part of a descriptor is read
//! (label, prose, position, form, admitted values, default).
//!
//! The members read are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AllowedValue,ComputeEnvironmentConfiguration")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, provider_named_by};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The connection types whose connector is handed the spill of a federated query, one per way
/// of reaching a source that publishes it: a relational engine, a warehouse reached as a
/// database user, the two document stores, a wide-column store and a vendor's warehouse.
const SPILLING_TYPES: &[&str] = &[
    "POSTGRESQL",
    "REDSHIFT",
    "DOCUMENTDB",
    "MONGODB",
    "HBASE",
    "BIGQUERY",
];

/// The switch that turns the spill's encryption off is published under the label the connector
/// framework PUBLISHES for it, reproduced as published, and the bucket the rows are spilled to
/// is published with NO form at all — the catalog publishes a pattern only where it records
/// one, so a client is handed no check the service itself does not publish.
#[tokio::test]
async fn the_frameworks_spill_parameters_are_published_as_the_catalog_publishes_them() {
    let router = emulator();

    let mut read_any = false;
    for connection_type in SPILLING_TYPES {
        let read = describe(&router, connection_type).await;
        for member in [
            "AthenaConnectionProperties",
            "PythonConnectionProperties",
            "SparkConnectionProperties",
        ] {
            let Some(published) = read.get(member) else {
                continue;
            };
            if let Some(switch) = published.get("disable_spill_encryption") {
                read_any = true;
                let case = format!("{connection_type}/{member}/disable_spill_encryption");
                assert_eq!(
                    switch.get("DisplayName").and_then(Value::as_str),
                    Some("Disable Spill Encrpyiton"),
                    "case {case}: expected the label the catalog publishes, got {switch}"
                );
            }
            if let Some(bucket) = published.get("spill_bucket") {
                read_any = true;
                let case = format!("{connection_type}/{member}/spill_bucket");
                let forms = bucket["Validations"].as_array().cloned().unwrap_or_default();
                assert!(
                    forms.is_empty(),
                    "case {case}: the catalog publishes no form for the spill bucket, got \
                     {forms:?}"
                );
            }
        }
    }
    assert!(
        read_any,
        "the catalog publishes the framework's spill for at least one type, and this walk read \
         none"
    );
}

/// One parameter the connector of a DATABASE takes beside the framework's spill: the key, what
/// the catalog states the value is, and the position it is presented at.
struct DatabaseParameter {
    /// The key the value is addressed by.
    key: &'static str,
    /// What the catalog states the value is.
    description: &'static str,
    /// The position the configuration presents it at.
    order: i64,
}

/// The three the connector reading a relational engine publishes, after the four of the spill.
///
/// RECORDED catalog text: the version of the engine is stated as what the value is FOR, and the
/// scale as what a scale of a numeric type is.
const DATABASE_PARAMETERS: &[DatabaseParameter] = &[
    DatabaseParameter {
        key: "database_version",
        description: "The database version being used for this connection",
        order: 5,
    },
    DatabaseParameter {
        key: "default_scale",
        description: "Default value for scale of type Numeric, representing the decimal digits \
                      in the fractional part, to the right of the decimal point.",
        order: 6,
    },
    DatabaseParameter {
        key: "is_fips_enabled",
        description: "Whether the connector calls the FIPS 140-3 validated endpoints of the \
                      services it reaches",
        order: 7,
    },
];

/// The engines whose federated-query connector is the one that reads a DATABASE: engines of four
/// different vendors reached over JDBC, and the warehouse reached as a database user of its own.
const DATABASE_QUERY_TYPES: &[&str] = &["MYSQL", "POSTGRESQL", "ORACLE", "DB2", "REDSHIFT"];

/// The connector a federated query reads a RELATIONAL ENGINE through publishes its own
/// parameters beside the framework's spill: the version of the engine, the scale a decimal with
/// none of its own is read at, and whether the services it calls are reached on their FIPS
/// endpoints — each at the position the catalog records for it, the switch admitting the two
/// literals and taking the one it is left at.
#[tokio::test]
async fn a_database_querys_own_parameters_are_published_for_every_engine_read_that_way() {
    let router = emulator();

    for connection_type in DATABASE_QUERY_TYPES {
        let read = describe(&router, connection_type).await;
        let published = &read["AthenaConnectionProperties"];
        for parameter in DATABASE_PARAMETERS {
            let case = format!("{connection_type}/{}", parameter.key);
            let descriptor = &published[parameter.key];
            assert_eq!(
                descriptor.get("Description").and_then(Value::as_str),
                Some(parameter.description),
                "case {case}: expected {:?}, got {descriptor}",
                parameter.description
            );
            assert_eq!(
                descriptor.get("Order").and_then(Value::as_i64),
                Some(parameter.order),
                "case {case}: expected position {}, got {descriptor}",
                parameter.order
            );
        }
        let case = format!("{connection_type}/is_fips_enabled");
        let switch = &published["is_fips_enabled"];
        let admitted: Vec<String> = switch["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value["Value"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            admitted,
            vec!["false".to_string(), "true".to_string()],
            "case {case}: expected the two literals in the published order, got {switch}"
        );
        assert_eq!(
            switch.get("DefaultValue").and_then(Value::as_str),
            Some("false"),
            "case {case}: expected the value the switch is left at, got {switch}"
        );
    }
}

/// A source read through a connector that is NOT the one reading a database publishes none of
/// those three parameters: they are that connector's own, so they follow the connector and not
/// the fact that a federated catalog queries the source.
#[tokio::test]
async fn a_source_read_through_another_connector_publishes_none_of_them() {
    let router = emulator();

    for connection_type in ["HBASE", "DOCUMENTDB", "BIGQUERY"] {
        let read = describe(&router, connection_type).await;
        let published = &read["AthenaConnectionProperties"];
        for parameter in DATABASE_PARAMETERS {
            assert!(
                published.get(parameter.key).is_none(),
                "case {connection_type}/{}: expected no parameter of the database connector's, \
                 got {published}",
                parameter.key
            );
        }
    }
}

/// The types whose compute-environment configurations the identity rule is read on: a relational
/// engine usable from three environments, a document store, a wide-column store queried through
/// a federated catalog alone, a SaaS source read from the Spark runtime and a VPC path.
const CONFIGURED_TYPES: &[&str] = &["MYSQL", "MONGODB", "HBASE", "MIXPANEL", "NETWORK"];

/// Every compute environment's configuration is NAMED by the environment it configures as the
/// catalog publishes that name — the runtime's own name as a word, not the modelled value as the
/// enum spells it — and the configuration of the environment a FEDERATED QUERY runs in requires
/// the connection's placement in a network, because the connector it loads runs inside the
/// network the source is reached in.
#[tokio::test]
async fn each_compute_environment_configuration_is_named_as_the_catalog_publishes_it() {
    let router = emulator();

    let mut read_any = false;
    for connection_type in CONFIGURED_TYPES {
        let read = describe(&router, connection_type).await;
        let Some(configurations) = read["ComputeEnvironmentConfigurations"].as_object() else {
            continue;
        };
        for (environment, configuration) in configurations {
            read_any = true;
            let case = format!("{connection_type}/{environment}");
            let published = match environment.as_str() {
                "ATHENA" => "Athena",
                "SPARK" => "Spark",
                "PYTHON" => "Python",
                other => panic!("case {case}: unexpected compute environment {other}"),
            };
            assert_eq!(
                configuration.get("Name").and_then(Value::as_str),
                Some(published),
                "case {case}: expected the environment named {published:?}, got {configuration}"
            );
            assert_eq!(
                configuration.get("ComputeEnvironment").and_then(Value::as_str),
                Some(environment.as_str()),
                "case {case}: expected the modelled value beside the name, got {configuration}"
            );
            let placement_required = environment == "ATHENA" || connection_type == &"NETWORK";
            assert_eq!(
                configuration
                    .get("PhysicalConnectionPropertiesRequired")
                    .and_then(Value::as_bool),
                Some(placement_required),
                "case {case}: expected the placement required: {placement_required}, got \
                 {configuration}"
            );
        }
    }
    assert!(
        read_any,
        "every one of these types publishes a compute environment, and this walk read none"
    );
}

/// One create property of a connector reached at an ADDRESS, as the catalog publishes it.
struct AddressedProperty {
    /// The type read.
    connection_type: &'static str,
    /// The key the value is addressed by.
    key: &'static str,
    /// What the catalog states the value is.
    description: &'static str,
    /// The label the catalog publishes it under.
    display_name: &'static str,
    /// The position the catalog presents it at, where it records one of the property's own.
    order: Option<i64>,
    /// What the published form requires of the value, or `None` where the catalog publishes no
    /// form for it.
    validation: Option<&'static str>,
}

/// The address and the ports of the stores reached at one: the wide-column store, whose own form
/// the catalog records positions for, and the relational engines and document stores reached at a
/// host beside it.
const ADDRESSED_PROPERTIES: &[AddressedProperty] = &[
    AddressedProperty {
        connection_type: "HBASE",
        key: "HOST",
        description: "Hostname.",
        display_name: "Host",
        order: Some(2),
        validation: Some("Host contains invalid characters"),
    },
    AddressedProperty {
        connection_type: "HBASE",
        key: "HBASE_PORT",
        description: "Hbase Port number.",
        display_name: "Hbase Port",
        order: Some(3),
        validation: None,
    },
    AddressedProperty {
        connection_type: "HBASE",
        key: "ZOOKEEPER_PORT",
        description: "Zookeeper Port number.",
        display_name: "Zookeeper Port",
        order: Some(4),
        validation: None,
    },
    AddressedProperty {
        connection_type: "MYSQL",
        key: "HOST",
        description: "Hostname.",
        display_name: "Host",
        order: None,
        validation: Some("Host contains invalid characters"),
    },
    AddressedProperty {
        connection_type: "MYSQL",
        key: "PORT",
        description: "Port number.",
        display_name: "Port",
        order: None,
        validation: Some("Entry must be a port number"),
    },
    AddressedProperty {
        connection_type: "MYSQL",
        key: "DATABASE",
        description: "Database name.",
        display_name: "Database",
        order: None,
        validation: None,
    },
    AddressedProperty {
        connection_type: "REDSHIFT",
        key: "DB_USER",
        description: "Database user.",
        display_name: "DB User",
        order: None,
        validation: None,
    },
    AddressedProperty {
        connection_type: "MONGODB",
        key: "HOST",
        description: "Hostname.",
        display_name: "Host",
        order: None,
        validation: Some("Host contains invalid characters"),
    },
    AddressedProperty {
        connection_type: "MONGODB",
        key: "AUTHENTICATION_DATABASE",
        description: "Authentication database.",
        display_name: "Authentication Database",
        order: None,
        validation: None,
    },
];

/// Each create property of a connector reached at an address is published as the catalog
/// publishes it: what the value IS in the catalog's own words rather than a sentence about the
/// product, the label composed from the key unless the catalog records one of its own, the
/// position recorded for the property where it records one, and the form recorded for the value
/// — the characters a host name is written with for an address, and no form at all for a port of
/// a cluster the catalog publishes none for.
#[tokio::test]
async fn a_connector_reached_at_an_address_publishes_that_address_as_recorded() {
    let router = emulator();

    for row in ADDRESSED_PROPERTIES {
        let case = format!("{}/{}", row.connection_type, row.key);
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["ConnectionProperties"][row.key];
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(row.description),
            "case {case}: expected {:?}, got {descriptor}",
            row.description
        );
        assert_eq!(
            descriptor.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case}: expected the label {:?}, got {descriptor}",
            row.display_name
        );
        if let Some(order) = row.order {
            assert_eq!(
                descriptor.get("Order").and_then(Value::as_i64),
                Some(order),
                "case {case}: expected position {order}, got {descriptor}"
            );
        }
        let published: Vec<String> = descriptor["Validations"]
            .as_array()
            .map(|forms| {
                forms
                    .iter()
                    .filter_map(|form| form["Description"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<String> = row
            .validation
            .map(|required| vec![required.to_string()])
            .unwrap_or_default();
        assert_eq!(
            published, expected,
            "case {case}: expected the form {expected:?}, got {descriptor}"
        );
    }
}

/// One half of an account's own credential, and what the catalog states it is: the shared
/// account for a connector whose row records none of its own, and the connector's own where its
/// row records one.
const CREDENTIAL_HALVES: &[(&str, &str, &str)] = &[
    ("MYSQL", "USERNAME", "Enter your username."),
    ("MYSQL", "PASSWORD", "Enter your password."),
    ("SNOWFLAKE", "USERNAME", "Enter your username."),
    ("SNOWFLAKE", "PASSWORD", "Enter your password."),
    ("DOCUMENTDB", "USERNAME", "Enter your username."),
    ("MIXPANEL", "USERNAME", "Mixpanel Basic auth login username."),
];

/// Each half of an account's own credential is published as the catalog states it: the
/// credential is the CALLER's, so a connector whose row records no account of its own is
/// published with the catalog's own request for it, and a connector whose row records what its
/// provider calls the value is published with that.
#[tokio::test]
async fn each_half_of_an_accounts_credential_is_published_as_the_catalog_states_it() {
    let router = emulator();

    for (connection_type, key, description) in CREDENTIAL_HALVES {
        let case = format!("{connection_type}/{key}");
        let read = describe(&router, connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["BasicAuthenticationProperties"][*key];
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(*description),
            "case {case}: expected {description:?}, got {descriptor}"
        );
    }
}

/// The collaboration platform's connector publishes its OWN account of the provider's two
/// endpoints — the product named as the provider writes it — asks its token for the access the
/// connector itself records, and publishes that access under the name of the member, as a value
/// the caller READS rather than states.
#[tokio::test]
async fn a_connectors_own_oauth2_endpoints_are_published_as_its_row_records_them() {
    let router = emulator();
    let read = describe(&router, "MICROSOFTTEAMS").await;
    let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];

    for (key, description) in [
        ("AuthorizationCodeUrl", "Microsoft Teams Authorization code URL"),
        ("TokenUrl", "Microsoft Teams Token URL"),
    ] {
        let descriptor = &oauth2[key];
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(description),
            "case MICROSOFTTEAMS/{key}: expected {description:?}, got {descriptor}"
        );
        assert_eq!(
            descriptor["AllowedValues"][0]["Description"].as_str(),
            Some(description),
            "case MICROSOFTTEAMS/{key}: expected the address published as {description:?}, got \
             {descriptor}"
        );
    }

    let scope = &oauth2["Scope"];
    assert_eq!(
        scope.get("DisplayName").and_then(Value::as_str),
        Some("Scope"),
        "case MICROSOFTTEAMS/Scope: expected the member published under its own name, got {scope}"
    );
    assert_eq!(
        scope.get("PropertyType").and_then(Value::as_str),
        Some("READ_ONLY"),
        "case MICROSOFTTEAMS/Scope: expected the access published by the connector and read by \
         the caller, got {scope}"
    );
    let tenant = &read["ConnectionProperties"]["TENANT_ID"];
    assert_eq!(
        tenant.get("Description").and_then(Value::as_str),
        Some("Microsoft Teams Tenant ID"),
        "case MICROSOFTTEAMS/TENANT_ID: expected the tenant published as this row records it, \
         got {tenant}"
    );
}

/// One connector authorized through an OAuth2 authorization server: the grant its own flow
/// obtains its token by, and the grants its row admits — each with the label it is published
/// under and the account its row records of it, which is the label where the row records none.
struct GrantedConnector {
    /// The type read.
    connection_type: &'static str,
    /// The grant a create that states none takes, which is the one its own flow uses.
    grant: &'static str,
    /// The grants its row admits, in the order the catalog lists them: the value, the label and
    /// the account.
    admitted: &'static [(&'static str, &'static str, &'static str)],
    /// Whether that row records an account of the client application the caller registered: a
    /// row that records one states its provider in its own words, so the sentence composed from
    /// the published name is read for the rows that record none ([`provider_named_by`]).
    names_its_own_client_application: bool,
}

/// One row per shape of recorded grant: three providers authorized by one grant each, and a
/// table catalog whose exchange takes a signed assertion beside the refresh token it presents.
const GRANTED_CONNECTORS: &[GrantedConnector] = &[
    GrantedConnector {
        connection_type: "MICROSOFTTEAMS",
        grant: "AUTHORIZATION_CODE",
        admitted: &[(
            "AUTHORIZATION_CODE",
            "Authorization Code",
            "Authorization Code",
        )],
        names_its_own_client_application: false,
    },
    GrantedConnector {
        connection_type: "BLACKBAUD",
        grant: "AUTHORIZATION_CODE",
        admitted: &[(
            "AUTHORIZATION_CODE",
            "Authorization Code",
            "Authorization Code",
        )],
        names_its_own_client_application: false,
    },
    GrantedConnector {
        connection_type: "DOMO",
        grant: "CLIENT_CREDENTIALS",
        admitted: &[(
            "CLIENT_CREDENTIALS",
            "Client Credentials",
            "Client Credentials.",
        )],
        names_its_own_client_application: false,
    },
    GrantedConnector {
        connection_type: "WORKDAYICEBERGRESTCATALOG",
        grant: "REFRESH_TOKEN",
        admitted: &[
            ("REFRESH_TOKEN", "Refresh Token", "Refresh Token"),
            ("JWT_BEARER", "JWT Bearer", "JWT Bearer"),
        ],
        names_its_own_client_application: true,
    },
];

/// A connector authorized through an OAuth2 authorization server publishes the grants ITS OWN
/// ROW records: the grant property admits those values and no other, takes the one its own flow
/// uses when a create states none, and publishes each under the label of the grant with the
/// account its row records of it — a client is offered the grants the connector supports rather
/// than every grant the model declares.
#[tokio::test]
async fn an_oauth2_connector_publishes_the_one_grant_its_flow_uses() {
    let router = emulator();

    for row in GRANTED_CONNECTORS {
        let connection_type = row.connection_type;
        let case = format!("{connection_type}/OAuth2GrantType");
        let read = describe(&router, connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"]["OAuth2GrantType"];
        assert_eq!(
            descriptor.get("DefaultValue").and_then(Value::as_str),
            Some(row.grant),
            "case {case}: expected the grant a create that states none takes, got {descriptor}"
        );
        let admitted = descriptor["AllowedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            admitted.len(),
            row.admitted.len(),
            "case {case}: expected the grants this connector's row records, got {descriptor}"
        );
        for (published, (grant, label, account)) in admitted.iter().zip(row.admitted) {
            assert_eq!(
                published["Value"].as_str(),
                Some(*grant),
                "case {case}: expected {grant}, got {descriptor}"
            );
            assert_eq!(
                published["DisplayName"].as_str(),
                Some(*label),
                "case {case}: expected the grant labelled {label:?}, got {descriptor}"
            );
            assert_eq!(
                published["Description"].as_str(),
                Some(*account),
                "case {case}: expected the grant published as {account:?}, got {descriptor}"
            );
        }
        // What the grant property itself IS names the PROVIDER whose data the token it obtains
        // reaches — the same provider the descriptors of the caller's own connected app name —
        // so a client renders that provider's own field rather than one sentence shared by every
        // connector.
        if row.names_its_own_client_application {
            continue;
        }
        let expected = format!(
            "The authorization grant type used when requesting access to your {} data.",
            provider_named_by(&read["AuthenticationConfiguration"]["OAuth2Properties"])
        );
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case}: expected the grant described as {expected:?}, got {descriptor}"
        );
    }
}

/// One authentication type a connector's row records as admitted, with the label and the
/// account the catalog publishes that mechanism under: every mechanism is published as the
/// VALUE spells it, followed by what it is, so one mechanism is named one way wherever this
/// document names it.
const ADMITTED_MECHANISMS: &[(&str, &str, &str, &str)] = &[
    ("DOCUMENTDB", "IAM", "IAM", "IAM Authentication"),
    ("DOCUMENTDB", "BASIC", "BASIC", "BASIC Authentication"),
    ("MYSQL", "BASIC", "BASIC", "BASIC Authentication"),
];

/// The authentication a connection of a type may be created with is the set that type's own row
/// records, published both as the values its `AuthenticationType` admits and as the
/// capabilities of the type — so a client is offered every mechanism the connector takes and
/// each is published as the catalog words it.
#[tokio::test]
async fn the_mechanisms_a_connector_admits_are_published_from_its_own_row() {
    let router = emulator();

    for (connection_type, kind, label, account) in ADMITTED_MECHANISMS {
        let case = format!("{connection_type}/{kind}");
        let read = describe(&router, connection_type).await;
        let supported: Vec<String> = read["Capabilities"]["SupportedAuthenticationTypes"]
            .as_array()
            .map(|types| {
                types
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            supported.contains(&(*kind).to_string()),
            "case {case}: expected the mechanism among the type's capabilities, got {supported:?}"
        );
        let admitted = read["AuthenticationConfiguration"]["AuthenticationType"]["AllowedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let published = admitted
            .iter()
            .find(|value| value["Value"].as_str() == Some(*kind))
            .unwrap_or_else(|| panic!("case {case}: expected {kind} admitted, got {admitted:?}"));
        assert_eq!(
            published["DisplayName"].as_str(),
            Some(*label),
            "case {case}: expected the mechanism labelled {label:?}, got {published}"
        );
        assert_eq!(
            published["Description"].as_str(),
            Some(*account),
            "case {case}: expected {account:?}, got {published}"
        );
    }
}
