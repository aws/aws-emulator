// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what `DescribeConnectionType` answers for the connectors that reach a
//! LAKEHOUSE, a TABLE CATALOG read over the Iceberg REST protocol, a WAREHOUSE and the
//! relational engines a federated catalog queries.
//!
//! The rule under test: what the catalog publishes ABOUT a member — the account of what the
//! value is, the label it is rendered under, who supplies it, the form it is matched against,
//! the values it admits and the grants whose creates it is due of — is recorded PER CONNECTOR
//! and per compute environment, so a read of one connection type answers that connector's own
//! entry and never a sentence, a label or a flag composed for connectors in general. The same
//! rule decides the mechanism an authentication type is published as (the name the provider
//! gives it), the account of the client application the caller registered (stated once, for the
//! member of the OAuth2 configuration and for the key a create states the same value under) and
//! the parameters of the connector a federated query reads an engine through.
//!
//! The rows of each table differ along what the rule generalises over: the product reached (a
//! lakehouse warehouse, four table catalogs of three vendors, a warehouse addressed by its own
//! keys, two relational engines), how many grants the connector's exchange admits, whether its
//! row records an account, a label, a form or no form at all for a member, and whether the type
//! is queryable through a federated catalog. Each table also carries a CONTROL row whose entry
//! records nothing of its own, which is answered with the shared descriptor.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! The members read (`AuthenticationConfiguration$OAuth2Properties`,
//! `$CustomAuthenticationProperties`, `$AuthenticationType`, `ConnectionProperties`,
//! `ComputeEnvironmentConfigurations`, `AthenaConnectionProperties`) and the per-property fields
//! (`Description`, `DisplayName`, `Required`, `Format`, `PropertyType`, `AllowedValues`,
//! `Validations`, `ConditionallyRequired`, `Updatable`) are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,AllowedValue,Validation")`).

use fancy_regex::Regex;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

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

/// The OAuth2 configuration of the type read.
fn oauth2(read: &Value) -> &Value {
    &read["AuthenticationConfiguration"]["OAuth2Properties"]
}

/// One connector whose OAuth2 configuration this table reads: what its own entry records of the
/// endpoint its token is obtained at, of the scopes that token is asked for, and of the client
/// application the CALLER registered with its provider.
struct Oauth2EntryRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The account its entry records of the token endpoint.
    token_url_description: &'static str,
    /// The label its entry records for the scopes, and who supplies them.
    scope: (&'static str, &'static str),
    /// The accounts its entry records of the client application the caller registered: the id
    /// and the secret, each published under both keys the document states the value under.
    client_application: (&'static str, &'static str),
}

/// One row per connector whose entry records its own account of those members — a lakehouse
/// warehouse, the table catalogs of three vendors and the one the protocol's own kind publishes —
/// and one CONTROL whose entry records none of them.
const OAUTH2_ENTRY_ROWS: &[Oauth2EntryRow] = &[
    Oauth2EntryRow {
        case: "a lakehouse whose token endpoint is its own workspace's",
        connection_type: "DATABRICKS",
        token_url_description: "The OIDC token endpoint of the same Databricks workspace as the \
                                instance URL, for example \
                                https://my-workspace.cloud.databricks.com/oidc/v1/token.",
        scope: ("OAuth Scopes", "READ_ONLY"),
        client_application: (
            "Enter the OAuth client ID (application ID) of your Databricks service principal.",
            "Enter the OAuth secret of your Databricks service principal.",
        ),
    },
    Oauth2EntryRow {
        case: "the table catalog of that same vendor",
        connection_type: "DATABRICKSICEBERGRESTCATALOG",
        token_url_description: "Databricks Iceberg REST Catalog token URL.",
        scope: ("OAuth Scopes", "READ_ONLY"),
        // This row records no account of the caller's own connected app, so the one every
        // connector authorized through a provider's authorization server publishes is answered.
        client_application: (
            "Enter the clientId of your Databricks Iceberg REST Catalog connected app.",
            "Enter the ClientSecret of your Databricks Iceberg REST Catalog connected app.",
        ),
    },
    Oauth2EntryRow {
        case: "the table catalog of the protocol's own kind",
        connection_type: "ICEBERGRESTCATALOG",
        token_url_description: "Apache Iceberg REST Catalog token URL.",
        scope: ("OAuth Scopes", "READ_ONLY"),
        client_application: (
            "Enter the clientId of your Iceberg REST catalog.",
            "Enter the ClientSecret of your Iceberg REST catalog.",
        ),
    },
    Oauth2EntryRow {
        case: "the table catalog of the warehouse vendor",
        connection_type: "SNOWFLAKEICEBERGRESTCATALOG",
        token_url_description: "Snowflake Iceberg REST Catalog token URL.",
        scope: ("OAuth Scopes", "READ_ONLY"),
        client_application: (
            "Enter the clientId of your Snowflake Iceberg REST catalog.",
            "Enter the ClientSecret of your Iceberg REST catalog.",
        ),
    },
    Oauth2EntryRow {
        case: "the table catalog of the human-capital vendor",
        connection_type: "WORKDAYICEBERGRESTCATALOG",
        token_url_description: "Workday Data Connect token URL.",
        scope: ("OAuth Scopes", "READ_ONLY"),
        client_application: (
            "OAuth2.0 client_id of your Workday Tenant, used with the refresh token to obtain an \
             access token.",
            "OAuth2.0 client_secret of your Workday Tenant, used with the refresh token to \
             obtain an access token.",
        ),
    },
    Oauth2EntryRow {
        case: "a platform whose entry records no descriptor of its own, answered with the \
               account its published address carries and the shared label",
        connection_type: "ZOOM",
        token_url_description: "Zoom token URL.",
        scope: ("Scope", "READ_ONLY"),
        client_application: (
            "Enter the clientId of your Zoom connected app.",
            "Enter the ClientSecret of your Zoom connected app.",
        ),
    },
];

/// Each member of a connector's OAuth2 configuration is answered from THAT connector's own
/// entry: the account it records of the token endpoint, the label and the kind of value it
/// records for the scopes, and its account of the client application the caller registered —
/// which is published under the member of the configuration and under the key a create states
/// the same value under, because the two name one value.
#[tokio::test]
async fn each_connectors_own_oauth2_account_is_published_under_both_keys() {
    let router = emulator();

    for row in OAUTH2_ENTRY_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let published = oauth2(&read);

        let token_url = &published["TokenUrl"];
        assert_eq!(
            token_url.get("Description").and_then(Value::as_str),
            Some(row.token_url_description),
            "case {case:?}: expected the account this entry records of the token endpoint {:?}, \
             got {token_url}",
            row.token_url_description
        );

        let (label, supplied_by) = row.scope;
        let scope = &published["Scope"];
        assert_eq!(
            scope.get("DisplayName").and_then(Value::as_str),
            Some(label),
            "case {case:?}: expected the scopes published under {label:?}, got {scope}"
        );
        assert_eq!(
            scope.get("PropertyType").and_then(Value::as_str),
            Some(supplied_by),
            "case {case:?}: expected the scopes supplied as {supplied_by}, got {scope}"
        );
        assert_eq!(
            string_list(scope, "PropertyTypes"),
            vec![supplied_by.to_string()],
            "case {case:?}: the scopes state the one type they are supplied as, got {scope}"
        );

        let (client_id, client_secret) = row.client_application;
        for (key, expected) in [
            ("UserManagedClientApplicationClientId", client_id),
            ("UserManagedClientApplicationClientSecret", client_secret),
            ("USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET", client_secret),
        ] {
            let descriptor = &published[key];
            assert_eq!(
                descriptor.get("Description").and_then(Value::as_str),
                Some(expected),
                "case {case:?}: expected {key} published as {expected:?}, got {descriptor}"
            );
        }
    }
}

/// One authentication type a connector's entry admits, with the account and the label that entry
/// publishes the mechanism under.
struct MechanismRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The value of the modelled `AuthenticationType` the row is about.
    authentication_type: &'static str,
    /// The account the entry records of it.
    description: &'static str,
    /// The label the entry records for it.
    display_name: &'static str,
}

/// One row per shape of recorded mechanism: a provider that authenticates a user by a KEY PAIR,
/// the credentials a table catalog's own connector defines, an account of a relational engine,
/// and a CONTROL whose entry records nothing of its own.
const MECHANISM_ROWS: &[MechanismRow] = &[
    MechanismRow {
        case: "a warehouse whose users authenticate with a key pair",
        connection_type: "SNOWFLAKE",
        authentication_type: "CUSTOM",
        description: "KEY_PAIR Authentication",
        display_name: "KEY_PAIR",
    },
    MechanismRow {
        case: "a table catalog reached with the credentials its connector defines",
        connection_type: "ICEBERGRESTCATALOG",
        authentication_type: "CUSTOM",
        description: "Custom Authentication",
        display_name: "CUSTOM",
    },
    MechanismRow {
        case: "an engine reached with an account of its own",
        connection_type: "ORACLE",
        authentication_type: "BASIC",
        description: "Basic Authentication",
        display_name: "Basic",
    },
    MechanismRow {
        case: "a second engine reached the same way",
        connection_type: "POSTGRESQL",
        authentication_type: "BASIC",
        description: "Basic Authentication",
        display_name: "Basic",
    },
    MechanismRow {
        case: "an engine whose entry records nothing of its own for the mechanism",
        connection_type: "MYSQL",
        authentication_type: "BASIC",
        description: "BASIC Authentication",
        display_name: "BASIC",
    },
];

/// An admitted authentication type is published with the account AND the label the connector's
/// own entry records for it, while the value a create states stays the modelled one: a mechanism
/// a provider names itself is rendered under that name, and a mechanism no entry words is named
/// as the value spells it.
#[tokio::test]
async fn an_admitted_mechanism_is_published_as_the_connectors_entry_names_it() {
    let router = emulator();

    for row in MECHANISM_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["AuthenticationType"];
        let admitted = descriptor["AllowedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let published = admitted
            .iter()
            .find(|value| value["Value"].as_str() == Some(row.authentication_type))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {} admits {}, got {descriptor}",
                    row.connection_type, row.authentication_type
                )
            });
        assert_eq!(
            published["Description"].as_str(),
            Some(row.description),
            "case {case:?}: expected the mechanism published as {:?}, got {published}",
            row.description
        );
        assert_eq!(
            published["DisplayName"].as_str(),
            Some(row.display_name),
            "case {case:?}: expected the mechanism labelled {:?}, got {published}",
            row.display_name
        );
    }
}

/// One type and what its row records about the SECRET its credentials may be held in: the
/// sentence the form published for that value requires of it.
const STORED_SECRET_ROWS: &[(&str, &str)] = &[
    ("ORACLE", "Entry must be in IAM ARN format"),
    ("POSTGRESQL", "Entry must be in IAM ARN format"),
    // A row recording no form of its own is published with the one a connector the catalog
    // catalogues itself carries.
    ("MYSQL", "Entry must be in SecretsManager ARN format"),
];

/// The form the secret a connection's credentials may be held in is matched against is the one
/// the connector's own row records, and the one its kind of connector carries where the row
/// records none: what the catalog publishes about that value follows the row like every other
/// published descriptor.
#[tokio::test]
async fn the_stored_secrets_form_is_the_one_the_connectors_row_records() {
    let router = emulator();

    for (connection_type, requirement) in STORED_SECRET_ROWS {
        let read = describe(&router, connection_type).await;
        let secret = &read["AuthenticationConfiguration"]["SecretArn"];
        assert_eq!(
            secret["Validations"][0]["Description"].as_str(),
            Some(*requirement),
            "case {connection_type}: expected the form this row records, got {secret}"
        );
    }
}

/// The warehouse whose provider authenticates a user by a key pair publishes the keys its own
/// connector defines that credential map by, each as a credential a create has to carry.
#[tokio::test]
async fn the_key_pair_credentials_of_a_warehouse_are_published_as_its_connector_defines_them() {
    let router = emulator();

    let read = describe(&router, "SNOWFLAKE").await;
    let credentials = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"];
    for key in ["sfUser", "pem_private_key"] {
        let descriptor = &credentials[key];
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(key),
            "case SNOWFLAKE/{key}: the credential is keyed by the key this connector defines, \
             got {credentials}"
        );
        assert_eq!(
            descriptor.get("PropertyType").and_then(Value::as_str),
            Some("SECRET"),
            "case SNOWFLAKE/{key}: the credential is published as a secret, got {descriptor}"
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(true),
            "case SNOWFLAKE/{key}: a connection reached that way carries it, got {descriptor}"
        );
    }
}

/// The table catalog whose exchange takes a signed assertion beside the refresh token it
/// presents publishes BOTH grants, and every parameter only the assertion's leg is called with
/// is due of the creates that state that grant and of no other.
#[tokio::test]
async fn a_catalog_admitting_two_grants_states_each_legs_own_parameters() {
    let router = emulator();

    let read = describe(&router, "WORKDAYICEBERGRESTCATALOG").await;
    let published = oauth2(&read);
    let grant = &published["OAuth2GrantType"];
    let admitted: Vec<String> = grant["AllowedValues"]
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
        vec!["REFRESH_TOKEN".to_string(), "JWT_BEARER".to_string()],
        "case WORKDAYICEBERGRESTCATALOG: expected the grants this entry admits, got {grant}"
    );
    assert_eq!(
        grant.get("DefaultValue").and_then(Value::as_str),
        Some("REFRESH_TOKEN"),
        "case WORKDAYICEBERGRESTCATALOG: expected the grant a create that states none takes, got \
         {grant}"
    );

    for (key, description) in [
        ("USERNAME", "JWT subject (Workday Integration System User)"),
        (
            "PRIVATE_KEY_PEM",
            "The PEM-encoded private key the JWT assertion is signed with.",
        ),
    ] {
        let descriptor = &published[key];
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(description),
            "case WORKDAYICEBERGRESTCATALOG/{key}: expected {description:?}, got {descriptor}"
        );
        let conditions: Vec<String> = descriptor["ConditionallyRequired"]
            .as_array()
            .map(|conditions| {
                conditions
                    .iter()
                    .filter_map(|condition| {
                        condition["OAuth2GrantType"].as_str().map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            conditions,
            vec!["JWT_BEARER".to_string()],
            "case WORKDAYICEBERGRESTCATALOG/{key}: the assertion's own parameters are due of the \
             creates that state that grant, got {descriptor}"
        );
    }

    // This entry matches the endpoint its create writes against NO pattern, so the descriptor
    // carries no form rather than the one an address in general takes.
    let token_url = &published["TokenUrl"];
    assert_eq!(
        token_url["Validations"].as_array().map(Vec::len),
        Some(0),
        "case WORKDAYICEBERGRESTCATALOG/TokenUrl: this entry publishes no form, got {token_url}"
    );
}

/// The form the token endpoint of the warehouse vendor's own catalog server is matched against
/// admits an account's host in either region that vendor serves one in and a private link to it,
/// and rejects an address of any other host or path.
#[tokio::test]
async fn the_warehouse_catalogs_token_endpoint_admits_every_host_its_vendor_serves() {
    let router = emulator();

    let read = describe(&router, "SNOWFLAKEICEBERGRESTCATALOG").await;
    let token_url = &oauth2(&read)["TokenUrl"];
    let validation = &token_url["Validations"][0];
    assert_eq!(
        validation.get("Description").and_then(Value::as_str),
        Some("Entry must match the regular expression."),
        "case SNOWFLAKEICEBERGRESTCATALOG: the form states what it requires, got {token_url}"
    );
    let patterns = string_list(validation, "Patterns");
    let pattern = Regex::new(patterns.first().map_or("", String::as_str))
        .unwrap_or_else(|error| panic!("the published form must be a pattern: {error}"));
    for (address, admitted) in [
        (
            "https://my-account.snowflakecomputing.com/polaris/api/catalog/v1/oauth/tokens",
            true,
        ),
        (
            "https://my-account.snowflakecomputing.cn/polaris/api/catalog/v1/oauth/tokens",
            true,
        ),
        (
            "https://my-account.privatelink.snowflakecomputing.com/polaris/api/catalog/v1/oauth/tokens",
            true,
        ),
        (
            "https://my-account.example.com/polaris/api/catalog/v1/oauth/tokens",
            false,
        ),
        ("https://my-account.snowflakecomputing.com/oauth/tokens", false),
    ] {
        assert_eq!(
            pattern.is_match(address).unwrap_or(false),
            admitted,
            "case SNOWFLAKEICEBERGRESTCATALOG: the published form must {} {address:?}, got {:?}",
            if admitted { "admit" } else { "reject" },
            patterns.first()
        );
    }
}

/// The engines whose Spark driver is handed the table a job reads or writes: engines of three
/// vendors reached over a JDBC driver, and one whose row records that environment's own options
/// beside the ones every such engine publishes.
const JDBC_TABLE_OPTION_TYPES: &[&str] = &["ORACLE", "POSTGRESQL", "JDBC", "TERADATA"];

/// The TABLE option a source reached by a JDBC driver publishes is the catalog's own descriptor
/// of it: due of the job, under the label the catalog records, and written in the template the
/// catalog publishes for the value — the same descriptor for every store that driver reaches.
#[tokio::test]
async fn the_table_option_of_a_jdbc_source_is_the_catalogs_own_descriptor() {
    let router = emulator();

    for connection_type in JDBC_TABLE_OPTION_TYPES {
        let read = describe(&router, connection_type).await;
        let descriptor = &read["ConnectionOptions"]["dbtable"];
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(
                "For JDBC data stores that support schemas within a database, specify \
                 schema.table-name. If a schema is not provided, then the default schema is used."
            ),
            "case {connection_type}: expected the catalog's account of the table option, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor.get("DisplayName").and_then(Value::as_str),
            Some("Table"),
            "case {connection_type}: expected the label the catalog records, got {descriptor}"
        );
        assert_eq!(
            descriptor.get("Format").and_then(Value::as_str),
            Some("${schema}.${table}"),
            "case {connection_type}: expected the template the value is written in, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {connection_type}: the table the driver addresses is due of the job, got \
             {descriptor}"
        );
    }
}

/// The engines a FEDERATED CATALOG queries through the connector that reads a relational engine:
/// two read without an export, and one whose query reads it by exporting a result set.
const FEDERATED_DATABASE_TYPES: &[&str] = &["ORACLE", "REDSHIFT", "VERTICA"];

/// The connector a federated query reads a relational engine through publishes the catalog's own
/// account of its parameters — the engine's version, which a later update may rewrite, and the
/// scale a decimal value with none of its own is read at — for every engine read that way,
/// whether or not the query reads it by exporting a result set. And the environment itself is
/// described as the DATA INTERFACE the configuration configures.
#[tokio::test]
async fn the_federated_querys_database_parameters_are_published_for_every_engine_read_that_way() {
    let router = emulator();

    for connection_type in FEDERATED_DATABASE_TYPES {
        let read = describe(&router, connection_type).await;
        let published = &read["AthenaConnectionProperties"];

        let version = &published["database_version"];
        assert_eq!(
            version.get("Description").and_then(Value::as_str),
            Some("The database version being used for this connection"),
            "case {connection_type}: expected the catalog's account of the engine's version, got \
             {version}"
        );
        assert_eq!(
            version.get("Updatable").and_then(Value::as_bool),
            Some(true),
            "case {connection_type}: the engine a connection reads is upgraded without the \
             connection being created again, got {version}"
        );

        let scale = &published["default_scale"];
        assert_eq!(
            scale.get("Description").and_then(Value::as_str),
            Some(
                "Default value for scale of type Numeric, representing the decimal digits in the \
                 fractional part, to the right of the decimal point."
            ),
            "case {connection_type}: expected the catalog's account of the default scale, got \
             {scale}"
        );

        let configuration = &read["ComputeEnvironmentConfigurations"]["ATHENA"];
        assert_eq!(
            configuration.get("Description").and_then(Value::as_str),
            Some("Athena data interface configuration"),
            "case {connection_type}: the federated catalog's environment is described as the \
             data interface it configures, got {configuration}"
        );
    }
}

/// One type and whether the catalog publishes it as queryable through a federated catalog.
const FEDERATION_ROWS: &[(&str, bool)] = &[
    ("ORACLE", true),
    ("SNOWFLAKE", true),
    ("MYSQL", true),
    ("SQLSERVER", true),
    ("AZURESQL", false),
    ("TERADATA", false),
];

/// A type published as queryable through a FEDERATED CATALOG names the role that query assumes
/// to reach the source, and a type published for the runtimes alone names none: the role follows
/// the capability the catalog records and not the way the source is reached.
#[tokio::test]
async fn a_federating_type_names_the_role_its_federated_query_assumes() {
    let router = emulator();

    for (connection_type, federates) in FEDERATION_ROWS {
        let read = describe(&router, connection_type).await;
        assert_eq!(
            read["Capabilities"]["SupportsCatalogFederation"].as_bool(),
            Some(*federates),
            "case {connection_type}: the capability this table reads, got {}",
            read["Capabilities"]
        );
        let role = read["ConnectionProperties"].get("ROLE_ARN");
        assert_eq!(
            role.is_some(),
            *federates,
            "case {connection_type}: the role a federated query assumes is named exactly where \
             the catalog publishes the type as federating, got {}",
            read["ConnectionProperties"]
        );
        let Some(role) = role else {
            continue;
        };
        assert_eq!(
            role.get("Description").and_then(Value::as_str),
            Some(
                "Specify an IAM role from your account that will be used to access AWS Secret \
                 Manager and assign IP if VPC is specified."
            ),
            "case {connection_type}: expected the catalog's account of that role, got {role}"
        );
    }
}
