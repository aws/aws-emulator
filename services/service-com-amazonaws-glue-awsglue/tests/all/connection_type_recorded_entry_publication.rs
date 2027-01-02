// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ENTRY a `DescribeConnectionType` answers one connection type from.
//!
//! The rule under test: a read of a connection type answers that type's OWN catalog entry — the
//! account the catalog records of each member, the value it records for it, the cases it records
//! the value as due in and the form it records for it — and nothing the entry does not record is
//! composed onto it: no address a connector publishes none of, no form over a value the service
//! itself supplies, no condition naming a grant its authorization flow does not use, and no
//! credential key it does not define.
//!
//! The rows of each table differ along what the rule generalises over: which connector is read
//! and how its provider authorizes it (the authorization-code leg, the client-credentials
//! exchange), how many addresses the catalog publishes for an endpoint (none, one, several),
//! which member the recorded content is published in (the create's properties, the script's
//! options, the OAuth2 configuration, the connector's own credential map, the admitted
//! authentication types), and how the type is reached (a relational engine, a document store, a
//! service of this cloud, an application read over its vendor's API, a table catalog read over
//! the Iceberg REST protocol).
//!
//! The members read (`ConnectionProperties`, `ConnectionOptions`,
//! `AuthenticationConfiguration`, `ComputeEnvironmentConfigurations`,
//! `AthenaConnectionProperties`, `Capabilities`) and the per-property fields (`Description`,
//! `DisplayName`, `DefaultValue`, `Required`, `PropertyType`, `PropertyLocation`, `Phase`,
//! `AllowedValues`, `Validations`, `ConditionallyRequired`) are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,ComputeEnvironmentConfiguration")`).

use std::collections::BTreeSet;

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

/// The keys of one map member of an answer, or the empty set where the member is absent.
fn keys_of(body: &Value, member: &str) -> BTreeSet<String> {
    body.get(member)
        .and_then(Value::as_object)
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default()
}

/// The same, as a set written out by a row.
fn set_of(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// One descriptor of a connector's OAuth2 configuration, and what that connector's own entry
/// records about it.
struct Oauth2Row {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The member of the OAuth2 configuration read.
    key: &'static str,
    /// What the entry records the value IS, where the row states it.
    description: Option<&'static str>,
    /// The label it is published under, where the row states it.
    display_name: Option<&'static str>,
    /// The value it takes when a create states none, where the row states it.
    default_value: Option<&'static str>,
    /// Whether a create has to carry the value.
    required: bool,
    /// How the value is supplied.
    property_type: &'static str,
    /// The grants a create must state for the value to be due, or the empty list where the
    /// descriptor states no condition at all.
    grants: &'static [&'static str],
    /// Whether the catalog publishes a form the value is matched against.
    validated: bool,
}

/// The grant whose leg sends the user to the provider's authorization server.
const AUTHORIZATION_CODE: &str = "AUTHORIZATION_CODE";

/// The grant that obtains a token with the client application's own credentials.
const CLIENT_CREDENTIALS: &str = "CLIENT_CREDENTIALS";

/// One row per shape of recorded OAuth2 entry: the endpoint a connector publishes one address
/// for, the one it publishes two environments of, the one its create writes with a form of the
/// connector's own, the scopes each provider asks its token for, the token the exchange obtains,
/// and the secret of a client application the caller manages.
const OAUTH2_ROWS: &[Oauth2Row] = &[
    Oauth2Row {
        case: "an analytics suite's own account of the endpoint the user is sent to",
        connection_type: "ADOBEANALYTICS",
        key: "AuthorizationCodeUrl",
        description: Some("Adobe Analytics auth code URL."),
        display_name: None,
        default_value: Some("https://ims-na1.adobelogin.com/ims/authorize/v2"),
        required: false,
        property_type: "READ_ONLY",
        grants: &[AUTHORIZATION_CODE],
        validated: false,
    },
    Oauth2Row {
        case: "the scopes that suite asks its token for",
        connection_type: "ADOBEANALYTICS",
        key: "Scope",
        description: None,
        display_name: Some("Scope"),
        default_value: Some(
            "openid,read_organizations,additional_info.projectedProductContext,\
             additional_info.job_function",
        ),
        required: false,
        property_type: "READ_ONLY",
        grants: &[AUTHORIZATION_CODE],
        validated: false,
    },
    Oauth2Row {
        case: "the token that suite's authorization exchange obtains",
        connection_type: "ADOBEANALYTICS",
        key: "ACCESS_TOKEN",
        description: None,
        display_name: None,
        default_value: None,
        required: false,
        property_type: "SECRET",
        grants: &[AUTHORIZATION_CODE],
        validated: false,
    },
    Oauth2Row {
        case: "the secret of a client application the caller manages",
        connection_type: "ADOBEANALYTICS",
        key: "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
        description: None,
        display_name: Some("User Managed Client Secret"),
        default_value: None,
        required: true,
        property_type: "SECRET",
        grants: &[AUTHORIZATION_CODE],
        validated: false,
    },
    Oauth2Row {
        case: "a fundraising platform's own account of the endpoint the user is sent to",
        connection_type: "BLACKBAUD",
        key: "AuthorizationCodeUrl",
        description: Some("Select an authorization code URL to access Blackbaud instance."),
        display_name: None,
        default_value: Some("https://app.blackbaud.com/oauth/authorize"),
        required: false,
        property_type: "READ_ONLY",
        grants: &[AUTHORIZATION_CODE],
        validated: false,
    },
    Oauth2Row {
        case: "that platform's own token endpoint",
        connection_type: "BLACKBAUD",
        key: "TokenUrl",
        description: Some("Blackbaud's token URL."),
        display_name: None,
        default_value: Some("https://oauth2.sky.blackbaud.com/token"),
        required: true,
        property_type: "USER_INPUT",
        // A connector whose catalog records no grant of its own is authorized the way every
        // such connector is, so its token endpoint is due of a create that states THAT grant.
        grants: &[AUTHORIZATION_CODE],
        validated: true,
    },
    Oauth2Row {
        case: "a business-intelligence platform's own account of its token endpoint",
        connection_type: "DOMO",
        key: "TokenUrl",
        description: Some("The Token URL used to access Domo instance."),
        display_name: None,
        default_value: Some("https://api.domo.com/oauth/token"),
        // The provider runs one token endpoint for every account, so the service supplies the
        // address — and this entry records that every create of such a connection carries it.
        required: true,
        property_type: "READ_ONLY",
        grants: &[CLIENT_CREDENTIALS],
        validated: false,
    },
    Oauth2Row {
        case: "that platform's own account of the token it issues",
        connection_type: "DOMO",
        key: "ACCESS_TOKEN",
        description: Some("Access Token."),
        display_name: None,
        default_value: None,
        required: false,
        property_type: "SECRET",
        grants: &[CLIENT_CREDENTIALS],
        validated: false,
    },
    Oauth2Row {
        case: "the prompt that platform's authorization server shows",
        connection_type: "DOMO",
        key: "Prompt",
        description: None,
        display_name: None,
        default_value: Some("consent"),
        required: false,
        property_type: "READ_ONLY",
        grants: &[CLIENT_CREDENTIALS],
        validated: false,
    },
    Oauth2Row {
        case: "a lakehouse whose token endpoint is its own workspace's",
        connection_type: "DATABRICKS",
        key: "TokenUrl",
        description: None,
        display_name: None,
        default_value: None,
        required: true,
        property_type: "USER_INPUT",
        grants: &[CLIENT_CREDENTIALS],
        validated: true,
    },
    Oauth2Row {
        case: "the scopes that lakehouse's table catalog asks its token for",
        connection_type: "DATABRICKSICEBERGRESTCATALOG",
        key: "Scope",
        description: None,
        // That catalog's own row records the label the catalog gives the OAuth scopes, over the
        // member's own name, beside the access it publishes as the value the property takes.
        display_name: Some("OAuth Scopes"),
        default_value: Some("all-apis"),
        required: false,
        property_type: "READ_ONLY",
        grants: &[CLIENT_CREDENTIALS],
        validated: false,
    },
    Oauth2Row {
        case: "the scopes an e-signature monitor asks its token for",
        connection_type: "DOCUSIGNMONITOR",
        key: "Scope",
        description: None,
        display_name: Some("Scope"),
        default_value: Some("extended"),
        required: false,
        property_type: "READ_ONLY",
        grants: &[AUTHORIZATION_CODE],
        validated: false,
    },
    Oauth2Row {
        case: "the scopes a work-tracking platform asks its token for",
        connection_type: "ASANA",
        key: "Scope",
        description: None,
        display_name: Some("Scope"),
        default_value: Some("default"),
        required: false,
        property_type: "READ_ONLY",
        grants: &[AUTHORIZATION_CODE],
        validated: false,
    },
];

/// Each member of a connector's OAuth2 configuration is answered from THAT connector's own
/// entry: the account it records of the member, the value it records, the grant whose creates it
/// records the value as due of, and a form only where it records one.
#[tokio::test]
async fn each_connectors_own_oauth2_entry_is_published_for_it() {
    let router = emulator();

    for row in OAUTH2_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"][row.key];
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.key),
            "case {case:?}: {} publishes {} in its OAuth2 configuration, got {descriptor}",
            row.connection_type,
            row.key
        );
        if let Some(description) = row.description {
            assert_eq!(
                descriptor.get("Description").and_then(Value::as_str),
                Some(description),
                "case {case:?}: the account published is the one this entry records, got \
                 {descriptor}"
            );
        }
        if let Some(display_name) = row.display_name {
            assert_eq!(
                descriptor.get("DisplayName").and_then(Value::as_str),
                Some(display_name),
                "case {case:?}: the label published is the one this entry records, got \
                 {descriptor}"
            );
        }
        assert_eq!(
            descriptor.get("DefaultValue").and_then(Value::as_str),
            row.default_value,
            "case {case:?}: the value a create that states none takes is this entry's, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: whether a create has to carry the value is this entry's, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor.get("PropertyType").and_then(Value::as_str),
            Some(row.property_type),
            "case {case:?}: who supplies the value is this entry's, got {descriptor}"
        );
        assert_eq!(
            string_list(descriptor, "PropertyTypes"),
            vec![row.property_type.to_string()],
            "case {case:?}: the descriptor states the one type it is supplied as, got \
             {descriptor}"
        );
        let grants: Vec<String> = descriptor["ConditionallyRequired"]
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
            grants,
            row.grants
                .iter()
                .map(|grant| (*grant).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: the value is due of a create that states the grant this connector's \
             own flow obtains its token by, got {descriptor}"
        );
        let validations = descriptor["Validations"].as_array().unwrap_or_else(|| {
            panic!("case {case:?}: every descriptor carries its validations, got {descriptor}")
        });
        assert_eq!(
            !validations.is_empty(),
            row.validated,
            "case {case:?}: a form is published only where this entry records one, got \
             {descriptor}"
        );
    }
}

/// The form each lakehouse row records for the endpoint its create writes: the warehouse's own
/// row admits the identity endpoint of a workspace on any cloud the vendor serves one on, and the
/// TABLE CATALOG of the same vendor records a form of its own — so neither is answered with the
/// other's, nor with the form an address in general takes.
#[tokio::test]
async fn the_lakehouse_token_endpoint_publishes_the_form_its_workspace_address_takes() {
    let router = emulator();

    for (connection_type, requirement, addresses) in [
        (
            "DATABRICKS",
            "Entry must be the /oidc/v1/token endpoint of a Databricks workspace.",
            // A workspace's identity endpoint on each of the clouds the vendor serves a
            // workspace on, another provider's endpoint, and a path of the same workspace that
            // issues no token.
            &[
                ("https://dbc-12ab34cd-5e6f.cloud.databricks.com/oidc/v1/token", true),
                ("https://my-workspace.azuredatabricks.net/oidc/v1/token", true),
                ("https://my-workspace.gcp.databricks.com/oidc/v1/token", true),
                ("https://api.domo.com/oauth/token", false),
                ("https://my-workspace.cloud.databricks.com/oidc/v2/token", false),
            ][..],
        ),
        (
            "DATABRICKSICEBERGRESTCATALOG",
            "Entry must match the regular expression.",
            // This row's own form: a workspace of the vendor's own cloud, with or without the
            // trailing separator, and nothing else.
            &[
                ("https://dbc-12ab34cd-5e6f.cloud.databricks.com/oidc/v1/token", true),
                ("https://my-workspace.cloud.databricks.com/oidc/v1/token/", true),
                ("https://my-workspace.azuredatabricks.net/oidc/v1/token", false),
                ("https://api.domo.com/oauth/token", false),
                ("https://my-workspace.cloud.databricks.com/oidc/v2/token", false),
            ][..],
        ),
    ] {
        let read = describe(&router, connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"];
        let validation = &descriptor["Validations"][0];
        assert_eq!(
            validation.get("Description").and_then(Value::as_str),
            Some(requirement),
            "case {connection_type}: the form states what it requires of the address, got \
             {descriptor}"
        );
        let patterns = string_list(validation, "Patterns");
        let pattern = Regex::new(patterns.first().map_or("", String::as_str))
            .unwrap_or_else(|error| {
                panic!(
                    "case {connection_type}: the published form must be a pattern, got \
                     {patterns:?} ({error})"
                )
            });
        for (address, admitted) in addresses {
            assert_eq!(
                pattern.is_match(address).unwrap_or(false),
                *admitted,
                "case {connection_type}: the published form must {} {address:?}, got {:?}",
                if *admitted { "admit" } else { "reject" },
                patterns.first()
            );
        }
    }
}

/// An endpoint a connector publishes SEVERAL addresses for is the environment of the product a
/// create picks, each address under the label the catalog publishes it under.
#[tokio::test]
async fn an_endpoint_published_per_environment_admits_each_under_its_own_label() {
    let router = emulator();

    let read = describe(&router, "DOCUSIGNMONITOR").await;
    let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"]["AuthorizationCodeUrl"];
    let published: Vec<(String, String)> = descriptor["AllowedValues"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| {
                    (
                        value["DisplayName"].as_str().unwrap_or_default().to_string(),
                        value["Value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        published,
        vec![
            (
                "Production".to_string(),
                "https://account.docusign.com/oauth/auth".to_string(),
            ),
            (
                "Developer".to_string(),
                "https://account-d.docusign.com/oauth/auth".to_string(),
            ),
        ],
        "case an e-signature monitor's two environments: each address is published under the \
         environment it authorizes against, got {descriptor}"
    );
    assert_eq!(
        descriptor.get("PropertyType").and_then(Value::as_str),
        Some("USER_INPUT"),
        "case an e-signature monitor's two environments: the create picks between them, got \
         {descriptor}"
    );
}

/// One connector whose own credential map a row reads: the key its provider issues the
/// credential under, and what the entry publishes about it.
struct CredentialRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The key the connector itself defines.
    key: &'static str,
    /// The label the entry records for it.
    display_name: &'static str,
    /// The account of the admitted authentication type the entry records, keyed by that type.
    authentication_type: (&'static str, &'static str),
}

/// One row per connector whose provider names the credential it issues: the work-tracking
/// platform's personal access token, and the table catalog's bearer token.
const CREDENTIAL_ROWS: &[CredentialRow] = &[
    CredentialRow {
        case: "a platform whose accounts issue a personal access token",
        connection_type: "ASANA",
        key: "patToken",
        display_name: "PAT Token",
        authentication_type: ("CUSTOM", "PAT Authentication"),
    },
    CredentialRow {
        case: "a table catalog called with a bearer token",
        connection_type: "DATABRICKSICEBERGRESTCATALOG",
        key: "BEARER_TOKEN",
        display_name: "Bearer token",
        // That catalog's own row words the mechanism its connector's credentials belong to.
        authentication_type: ("CUSTOM", "Custom Authentication"),
    },
];

/// The credential map of a connector is keyed by the keys THAT connector defines, each published
/// as a credential a create has to carry, and the authentication type it belongs to is published
/// with the account the connector's own entry records of it.
#[tokio::test]
async fn a_connectors_own_credential_keys_and_their_mechanism_are_published_for_it() {
    let router = emulator();

    for row in CREDENTIAL_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["AuthenticationConfiguration"];
        let credential = &configuration["CustomAuthenticationProperties"][row.key];
        assert_eq!(
            credential.get("Name").and_then(Value::as_str),
            Some(row.key),
            "case {case:?}: the credential is keyed by the key this connector defines, got {}",
            configuration["CustomAuthenticationProperties"]
        );
        assert_eq!(
            credential.get("PropertyType").and_then(Value::as_str),
            Some("SECRET"),
            "case {case:?}: the credential is published as a secret, got {credential}"
        );
        assert_eq!(
            credential.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: a connection reached with it has to carry it, got {credential}"
        );
        assert_eq!(
            credential.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: the label is the one this entry records, got {credential}"
        );
        let (kind, account) = row.authentication_type;
        let admitted = configuration["AuthenticationType"]["AllowedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let published = admitted
            .iter()
            .find(|value| value["Value"].as_str() == Some(kind))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {} admits {kind}, got {}",
                    row.connection_type, configuration["AuthenticationType"]
                )
            });
        assert_eq!(
            published.get("Description").and_then(Value::as_str),
            Some(account),
            "case {case:?}: the mechanism is published as this entry words it, got {published}"
        );
    }
}

/// One type published as queryable through a federated catalog, and the way it is reached.
struct FederatedRow {
    /// What the row is about, which is also the type read.
    connection_type: &'static str,
    /// What the row is about.
    case: &'static str,
    /// The parameters the CONNECTOR that query reaches the source through takes beside the
    /// shared spill, where the catalog records any for it — the empty list for a source whose
    /// connector takes the spill alone.
    connector_parameters: &'static [&'static str],
}

/// One row per way a source a FEDERATED CATALOG queries is reached: two relational engines of one
/// vendor, a document store, two services of this cloud, and an engine queried through a
/// federated catalog alone.
const FEDERATED_ROWS: &[FederatedRow] = &[
    FederatedRow {
        connection_type: "DB2",
        case: "a relational engine this service ships both a driver and a connector for",
        connector_parameters: DATABASE_QUERY_PARAMETERS,
    },
    FederatedRow {
        connection_type: "DB2AS400",
        case: "the same vendor's engine on its other platform",
        connector_parameters: DATABASE_QUERY_PARAMETERS,
    },
    FederatedRow {
        // The connector that queries a document store matches the names of its databases and
        // collections by the setting its own catalog records beside the spill.
        connection_type: "DOCUMENTDB",
        case: "a document store",
        connector_parameters: &["enable_case_insensitive_match"],
    },
    FederatedRow {
        connection_type: "CLOUDWATCH",
        case: "a service of this cloud",
        connector_parameters: &[],
    },
    FederatedRow {
        connection_type: "TIMESTREAM",
        case: "another service of this cloud",
        connector_parameters: &[],
    },
    FederatedRow {
        // An engine published for the federated catalog ALONE is still a relational engine, and
        // what the federated engine hands its connector is what it hands the connector of every
        // relational engine it queries.
        connection_type: "CLOUDERAIMPALA",
        case: "an engine queried through a federated catalog alone",
        connector_parameters: DATABASE_QUERY_PARAMETERS,
    },
];

/// The spill the engine running a federated query hands the connector it queries a source
/// through: where the rows a query cannot hold in memory are written and how they are encrypted.
const FEDERATED_QUERY_SPILL: &[&str] = &[
    "spill_bucket",
    "spill_prefix",
    "spill_kms_key_id",
    "disable_spill_encryption",
];

/// The parameters the connector that reads a RELATIONAL ENGINE takes beside that spill: the
/// version of the engine, the scale a decimal value with none of its own is read at, and whether
/// the services the connector calls are reached on their FIPS endpoints.
const DATABASE_QUERY_PARAMETERS: &[&str] = &["database_version", "default_scale", "is_fips_enabled"];

/// A type published as queryable through a federated catalog answers that query's own
/// configuration: the Athena environment's property map is the spill the federated engine hands
/// the connector, and the environment carries a configuration of its own. A type published for
/// the Spark runtime alone answers neither.
#[tokio::test]
async fn a_type_published_for_a_federated_catalog_answers_its_querys_spill() {
    let router = emulator();

    for row in FEDERATED_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        assert!(
            string_list(&read["Capabilities"], "SupportedComputeEnvironments")
                .iter()
                .any(|environment| environment == "ATHENA"),
            "case {case:?}: {} is published as queryable through a federated catalog, got {}",
            row.connection_type,
            read["Capabilities"]
        );
        let configured: BTreeSet<String> = set_of(FEDERATED_QUERY_SPILL)
            .into_iter()
            .chain(set_of(row.connector_parameters))
            .collect();
        assert_eq!(
            keys_of(&read, "AthenaConnectionProperties"),
            configured,
            "case {case:?}: {} answers the spill the federated engine hands its connector, got \
             {}",
            row.connection_type,
            read["AthenaConnectionProperties"]
        );
        let configuration = &read["ComputeEnvironmentConfigurations"]["ATHENA"];
        assert_eq!(
            configuration.get("ComputeEnvironment").and_then(Value::as_str),
            Some("ATHENA"),
            "case {case:?}: the environment carries a configuration of its own, got {}",
            read["ComputeEnvironmentConfigurations"]
        );
        let bucket = &read["AthenaConnectionProperties"]["spill_bucket"];
        assert_eq!(
            bucket.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: the query is handed a bucket to spill to, got {bucket}"
        );
    }

    // A store reached by a driver of this service's own that no federated catalog queries
    // answers no spill at all.
    let spark_only = describe(&router, "MONGODB").await;
    assert_eq!(
        keys_of(&spark_only, "AthenaConnectionProperties"),
        BTreeSet::new(),
        "case a store published for the Spark runtime alone: it answers no federated query's \
         spill, got {spark_only}"
    );
}

/// The create properties a row reads off one connector's own entry, and the keys that entry
/// does not publish.
struct PropertyRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The keys the entry publishes.
    published: &'static [&'static str],
    /// The keys it does not: a value published under a key of this connector's own is published
    /// once, under that key.
    absent: &'static [&'static str],
}

/// One row per shape of recorded create-property set: the engines this service ships both a
/// driver and a federated connector for, the lakehouse warehouse reached through a proxy of the
/// caller's, and the table catalogs read over the Iceberg REST protocol.
const PROPERTY_ROWS: &[PropertyRow] = &[
    PropertyRow {
        case: "a relational engine queried by a federated catalog",
        connection_type: "DB2",
        published: &[
            "HOST",
            "PORT",
            "DATABASE",
            "ENFORCE_SSL",
            "JDBC_PARAMS",
            "CATALOG_CASING_FILTER",
        ],
        absent: &["JDBC_ENFORCE_SSL"],
    },
    PropertyRow {
        case: "the same vendor's engine on its other platform",
        connection_type: "DB2AS400",
        published: &[
            "HOST",
            "PORT",
            "DATABASE",
            "ENFORCE_SSL",
            "JDBC_PARAMS",
            "CATALOG_CASING_FILTER",
        ],
        absent: &["JDBC_ENFORCE_SSL"],
    },
    PropertyRow {
        case: "a lakehouse warehouse reached through a proxy of the caller's",
        connection_type: "DATABRICKS",
        published: &[
            "HTTP_PATH",
            "WAREHOUSE_ID",
            "CATALOG_CASING_FILTER",
            "CREDENTIAL_VENDING_MODE",
            "CUSTOM_CERT_S3_LOCATION",
            "PROXY_HOST",
            "PROXY_PORT",
            "PROXY_MODE",
            "PROXY_PROTOCOL",
        ],
        absent: &["WAREHOUSE"],
    },
    PropertyRow {
        case: "a table catalog read over the Iceberg REST protocol",
        connection_type: "DATABRICKSICEBERGRESTCATALOG",
        published: &["WAREHOUSE", "SOURCE_CATALOG_LIST"],
        absent: &["HTTP_PATH"],
    },
];

/// Each connector's create properties are the ones ITS entry records, in the positions it
/// records them at, and a key it publishes a value under is published once.
#[tokio::test]
async fn each_connectors_own_create_properties_are_published_for_it() {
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
            let order = i64::try_from(position + 1).unwrap_or(i64::MAX);
            assert_eq!(
                descriptor.get("Order").and_then(Value::as_i64),
                Some(order),
                "case {case:?}: {key} is presented at the position this entry records, got \
                 {descriptor}"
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

/// The partitioners the driver of a document store ships, which its `partitioner` option admits.
const DOCUMENT_STORE_PARTITIONERS: &[&str] = &[
    "MongoDefaultPartitioner",
    "MongoSamplePartitioner",
    "MongoShardedPartitioner",
    "MongoSplitVectorPartitioner",
    "MongoPaginateByCountPartitioner",
    "MongoPaginateBySizePartitioner",
];

/// The Spark driver of a document store publishes the options it takes: the collection and the
/// database a job works on, the partitioner a read splits the collection with — the values that
/// driver ships and the one it splits with when a job names none — and the size of each
/// partition, in whole megabytes.
#[tokio::test]
async fn a_document_stores_spark_driver_publishes_the_partitioners_it_ships() {
    let router = emulator();

    for connection_type in ["MONGODB", "DOCUMENTDB"] {
        let read = describe(&router, connection_type).await;
        let options = &read["ComputeEnvironmentConfigurations"]["SPARK"]["ConnectionOptions"];
        for option in ["database", "collection", "partitioner"] {
            assert_eq!(
                options[option]["Name"].as_str(),
                Some(option),
                "case {connection_type}: the Spark driver takes {option}, got {options}"
            );
        }
        let partitioner = &options["partitioner"];
        let admitted: Vec<String> = partitioner["AllowedValues"]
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
            DOCUMENT_STORE_PARTITIONERS
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {connection_type}: the partitioners the driver ships are the values it \
             admits, got {partitioner}"
        );
        assert_eq!(
            partitioner["DefaultValue"].as_str(),
            Some("MongoDefaultPartitioner"),
            "case {connection_type}: a read that names no partitioner splits with the driver's \
             own, got {partitioner}"
        );
        let size = &options["partitionerOptions.partitionSizeMB"];
        let patterns = string_list(&size["Validations"][0], "Patterns");
        let pattern = Regex::new(patterns.first().map_or("", String::as_str))
            .unwrap_or_else(|error| {
                panic!(
                    "case {connection_type}: the published form must be a pattern, got \
                     {patterns:?} ({error})"
                )
            });
        for (value, admitted) in [("64", true), ("1", true), ("0", false), ("64mb", false)] {
            assert_eq!(
                pattern.is_match(value).unwrap_or(false),
                admitted,
                "case {connection_type}: the size is a whole number of megabytes, so the form \
                 must {} {value:?}, got {:?}",
                if admitted { "admit" } else { "reject" },
                patterns.first()
            );
        }
    }
}

/// Where a value of a REST-reached connector travels in the request its connector writes is
/// published where that connector's entry records it, and where the member ITSELF travels in
/// every such request the place is published for every connector: the scopes an OAuth2
/// authorization asks for travel in the body of the exchange that asks for them.
#[tokio::test]
async fn a_value_published_with_a_place_in_the_request_answers_that_place() {
    let router = emulator();

    for connection_type in ["DATABRICKSICEBERGRESTCATALOG", "ADOBEANALYTICS"] {
        let read = describe(&router, connection_type).await;
        let scope = &read["AuthenticationConfiguration"]["OAuth2Properties"]["Scope"];
        assert_eq!(
            scope.get("PropertyLocation").and_then(Value::as_str),
            Some("BODY"),
            "case {connection_type}: the scopes travel in the body of the exchange that asks for \
             them, got {scope}"
        );
    }
    // The credential a catalog's own token exchange is called with travels where that
    // connector's own entry records it.
    let read = describe(&router, "WORKDAYICEBERGRESTCATALOG").await;
    let credential = &read["AuthenticationConfiguration"]["OAuth2Properties"]["Authorization"];
    assert_eq!(
        credential.get("PropertyLocation").and_then(Value::as_str),
        Some("HEADER"),
        "case a catalog whose exchange is called with a credential: it travels where that entry \
         records it, got {credential}"
    );
    // And a member the catalog records no place for publishes none.
    let read = describe(&router, "ADOBEANALYTICS").await;
    let token_url = &read["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"];
    assert!(
        token_url.get("PropertyLocation").is_none(),
        "case a member the catalog records no place for: it publishes none, got {token_url}"
    );
}
