// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PER-CONNECTOR catalog a `DescribeConnectionType` answers: the
//! descriptors a connection type carries because of the CONNECTOR it is, beside the ones it
//! carries because of the way that connector reaches its source.
//!
//! The rule under test: a read of one connection type answers that connector's own published
//! catalog — the keys the provider's credential map is keyed by, the addresses of the
//! provider's authorization and token endpoints, the tenant keys its product addresses an
//! account by, the versions of its API a job may read through and the keys a runtime
//! addresses its properties by — over the descriptors every connector reached the same way
//! carries; so two connectors reached the same way answer differently wherever their own
//! catalogs differ, and no descriptor of one connector is answered for another.
//!
//! The suites are tables whose rows differ along what the rule generalises over: which
//! connector is read (a vendor API token connector, four OAuth2 connectors with different
//! providers, a multi-tenant SaaS product, a document store, an Amazon Web Services service,
//! a relational engine the catalog records nothing of its own for), which member of the
//! answer the connector's own data lands in (the credential map, the OAuth2 endpoints, the
//! create properties, the script options, a runtime's key overrides), and how many entries it
//! records.
//!
//! The members read (`AuthenticationConfiguration$CustomAuthenticationProperties`,
//! `$OAuth2Properties`, `ConnectionProperties`, `ConnectionOptions`,
//! `ComputeEnvironmentConfigurations$ConnectionPropertyNameOverrides`,
//! `SparkConnectionProperties`, `Capabilities`) and the per-property fields (`Name`,
//! `Description`, `Required`, `PropertyTypes`, `AllowedValues`, `DefaultValue`,
//! `DisplayName`, `Validations`) are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,ComputeEnvironmentConfiguration")`).

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::ops::types::CONNECTION_TYPE_VALUES;
use service_com_amazonaws_glue_awsglue::state::{connector_profile, CONNECTOR_PROFILES};
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_type_option_presentation::the_drivers_own_key;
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

/// The values a property admits, as a read answers them.
fn admitted(descriptor: &Value) -> Vec<String> {
    descriptor
        .get("AllowedValues")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value["Value"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The keys of a map member of a read, or the empty set where the member is absent.
fn keys_of(body: &Value, member: &str) -> BTreeSet<String> {
    body.get(member)
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// One row of the credential table: a connector that authenticates with a vendor API token,
/// and the keys its own credential map is keyed by.
struct CredentialRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The keys the connector itself defines.
    credentials: &'static [&'static str],
}

/// One row per shape of credential map the catalog records: two keys, one key spelled as the
/// provider spells a token, one spelled as a provider spells a key, and a connector the
/// catalog records no keys of its own for.
const CREDENTIAL_ROWS: &[CredentialRow] = &[
    CredentialRow {
        case: "a provider taking two keys",
        connection_type: "DATADOG",
        credentials: &["API_KEY", "APPLICATION_KEY"],
    },
    CredentialRow {
        case: "a provider taking one API token",
        connection_type: "DYNATRACE",
        credentials: &["apiToken"],
    },
    CredentialRow {
        case: "a provider taking one API key",
        connection_type: "SENDGRID",
        credentials: &["apiKey"],
    },
    CredentialRow {
        case: "a connector whose own credential keys the catalog records nothing of",
        connection_type: "AZURECOSMOS",
        credentials: &["CustomAuthenticationCredentials"],
    },
];

/// The credential map of a connector that authenticates with a vendor API token is keyed by the
/// keys THAT connector defines, and each entry is reported as a credential a create carries.
#[tokio::test]
async fn a_custom_authenticated_connector_publishes_its_own_credential_keys() {
    let router = emulator();

    for row in CREDENTIAL_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["AuthenticationConfiguration"];
        let published = keys_of(configuration, "CustomAuthenticationProperties");
        assert_eq!(
            published,
            row.credentials
                .iter()
                .map(|key| (*key).to_string())
                .collect::<BTreeSet<String>>(),
            "case {case:?}: {} publishes the keys its own connector defines, got {configuration}",
            row.connection_type
        );
        for key in row.credentials {
            let descriptor = &configuration["CustomAuthenticationProperties"][key];
            assert_eq!(
                descriptor.get("Name").and_then(Value::as_str),
                Some(*key),
                "case {case:?}: the credential is named by the key it is addressed under, got \
                 {descriptor}"
            );
            assert_eq!(
                string_list(descriptor, "PropertyTypes").first().map(String::as_str),
                Some("SECRET"),
                "case {case:?}: {key} is a credential, got {descriptor}"
            );
            assert!(
                descriptor
                    .get("Description")
                    .and_then(Value::as_str)
                    .is_some_and(|prose| !prose.is_empty()),
                "case {case:?}: {key} must say what the credential is, got {descriptor}"
            );
        }
    }
}

/// One row of the endpoint table: an OAuth2 connector, and the addresses its provider's own
/// authorization server is published at.
struct EndpointRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// How many addresses the token endpoint is published with.
    token_urls: usize,
    /// How many addresses the authorization endpoint is published with.
    authorization_code_urls: usize,
}

/// One row per shape of endpoint set: one address, two (one per environment of the product),
/// five (one per version of the provider's API), and an OAuth2 connector the catalog records
/// no endpoint of its own for.
const ENDPOINT_ROWS: &[EndpointRow] = &[
    EndpointRow {
        case: "a provider with one authorization server",
        connection_type: "HUBSPOT",
        token_urls: 1,
        authorization_code_urls: 1,
    },
    EndpointRow {
        case: "a product with a production and a test environment",
        connection_type: "SALESFORCE",
        token_urls: 2,
        authorization_code_urls: 2,
    },
    EndpointRow {
        case: "a provider with one endpoint per version of its API",
        connection_type: "FACEBOOKADS",
        token_urls: 5,
        authorization_code_urls: 5,
    },
    EndpointRow {
        case: "an OAuth2 connector the catalog records no endpoint of its own for",
        connection_type: "GOOGLECLOUDSTORAGE",
        token_urls: 0,
        authorization_code_urls: 0,
    },
];

/// An OAuth2 connector publishes the addresses of ITS provider's authorization server: the
/// values its token and authorization endpoints admit are the recorded ones, the default is
/// one of them, and a connector the catalog records none for publishes no value at all.
#[tokio::test]
async fn an_oauth2_connector_publishes_its_own_providers_endpoints() {
    let router = emulator();

    for row in ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        for (key, expected) in [
            ("TokenUrl", row.token_urls),
            ("AuthorizationCodeUrl", row.authorization_code_urls),
        ] {
            let descriptor = &oauth2[key];
            let values = admitted(descriptor);
            assert_eq!(
                values.len(),
                expected,
                "case {case:?}: {key} must admit the {expected} address(es) the catalog records \
                 for {}, got {descriptor}",
                row.connection_type
            );
            let default_value = descriptor.get("DefaultValue").and_then(Value::as_str);
            if expected == 0 {
                assert_eq!(
                    default_value, None,
                    "case {case:?}: a connector with no recorded {key} publishes no default \
                     either, got {descriptor}"
                );
                continue;
            }
            let default_value = default_value.unwrap_or_else(|| {
                panic!("case {case:?}: {key} must publish a default address, got {descriptor}")
            });
            assert!(
                default_value.starts_with("https://"),
                "case {case:?}: the published {key} is reached over HTTPS, got {descriptor}"
            );
            assert!(
                values.iter().any(|value| value == default_value),
                "case {case:?}: the default {key} must be one of the published addresses, got \
                 {descriptor}"
            );
            assert!(
                values.iter().all(|value| value.starts_with("https://")),
                "case {case:?}: every published {key} is reached over HTTPS, got {descriptor}"
            );
        }
    }

    // And two connectors reached the same way are reached through their OWN providers.
    let salesforce = describe(&router, "SALESFORCE").await;
    let hubspot = describe(&router, "HUBSPOT").await;
    assert_ne!(
        salesforce["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"]["DefaultValue"],
        hubspot["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"]["DefaultValue"],
        "case two OAuth2 connectors: each is authorized through its own provider, got \
         {salesforce} and {hubspot}"
    );
}

/// One row of the option table: a connector, one script option it publishes, and what that
/// option's descriptor must carry.
struct OptionRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The option read.
    option: &'static str,
    /// Whether a job must state it.
    required: bool,
    /// The values it admits, or the empty list for one admitting any value.
    admitted: &'static [&'static str],
    /// The value it takes when a job states none.
    default_value: Option<&'static str>,
}

/// One row per kind of option a connector publishes of its own: the version of a provider's
/// API with its own values and default, the same option published by another provider with
/// different values, a write option of one product, the keys a store's own driver takes, and
/// an option of an Amazon Web Services service client.
const OPTION_ROWS: &[OptionRow] = &[
    OptionRow {
        case: "the API version of one provider",
        connection_type: "DATADOG",
        option: "API_VERSION",
        required: true,
        admitted: &["v1", "v2"],
        default_value: Some("v2"),
    },
    OptionRow {
        case: "the API version of another provider",
        connection_type: "FACEBOOKADS",
        option: "API_VERSION",
        required: true,
        admitted: &["v17.0", "v18.0", "v19.0", "v20.0", "v21.0"],
        default_value: Some("v21.0"),
    },
    OptionRow {
        case: "a write option of one product",
        connection_type: "SALESFORCE",
        option: "TRANSFER_MODE",
        required: false,
        admitted: &["AUTOMATIC", "BULKV2", "REST_SYNC"],
        default_value: Some("AUTOMATIC"),
    },
    OptionRow {
        case: "a key a document store's own driver takes",
        connection_type: "MONGODB",
        option: "collection",
        required: true,
        admitted: &[],
        default_value: None,
    },
    OptionRow {
        case: "a table setting of an Amazon Web Services service client",
        connection_type: "DYNAMODB",
        option: "dynamodb.input.tableName",
        required: true,
        admitted: &[],
        default_value: None,
    },
    OptionRow {
        case: "a capacity setting of the same client",
        connection_type: "DYNAMODB",
        option: "dynamodb.throughput.read.percent",
        required: false,
        admitted: &[],
        default_value: Some("0.5"),
    },
];

/// A connector publishes its OWN script options: the keys its product's API takes, the values
/// each admits and the value it takes when a job states none — and the same key published by
/// two connectors is published with each connector's own values.
#[tokio::test]
async fn a_connector_publishes_its_own_script_options() {
    let router = emulator();

    for row in OPTION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["ConnectionOptions"][row.option];
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.option),
            "case {case:?}: {} must publish the option {}, got {}",
            row.connection_type,
            row.option,
            read["ConnectionOptions"]
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected Required {}, got {descriptor}",
            row.required
        );
        assert_eq!(
            admitted(descriptor),
            row.admitted
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the values {:?}, got {descriptor}",
            row.admitted
        );
        assert_eq!(
            descriptor.get("DefaultValue").and_then(Value::as_str),
            row.default_value,
            "case {case:?}: expected the default {:?}, got {descriptor}",
            row.default_value
        );
        // A script option of one compute environment is the option that environment's own
        // configuration carries too: one read cannot answer two option sets. What the
        // configuration adds is the POSITION the environment presents the options its own
        // driver takes at — a setting of the connection itself, addressed by a key of the
        // create's own vocabulary, is presented at none.
        let the_drivers_own_key = the_drivers_own_key(row.option);
        for environment in string_list(&read["Capabilities"], "SupportedComputeEnvironments") {
            let configured =
                &read["ComputeEnvironmentConfigurations"][&environment]["ConnectionOptions"];
            let (presented, order) = configured
                .get(row.option)
                .cloned()
                .map(|mut descriptor| {
                    let order = descriptor
                        .as_object_mut()
                        .and_then(|descriptor| descriptor.remove("Order"));
                    (descriptor, order)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the {environment} configuration must carry the {} \
                         descriptor, got {configured}",
                        row.option
                    )
                });
            assert_eq!(
                Some(&presented),
                read["ConnectionOptions"].get(row.option),
                "case {case:?}: the {environment} configuration must carry the same {} \
                 descriptor, got {configured}",
                row.option
            );
            assert_eq!(
                order
                    .as_ref()
                    .and_then(Value::as_i64)
                    .is_some_and(|order| order >= 1),
                the_drivers_own_key,
                "case {case:?}: the {environment} configuration presents the options its own \
                 driver takes at a position and the connection's own settings at none, got \
                 {order:?} for {}",
                row.option
            );
            assert!(
                read["ConnectionOptions"][row.option].get("Order").is_none(),
                "case {case:?}: the options map a job writes is addressed by key and presents \
                 nothing, got {}",
                read["ConnectionOptions"][row.option]
            );
        }
    }

    // The same key, published by two providers with their own versions and defaults.
    let datadog = describe(&router, "DATADOG").await;
    let facebook = describe(&router, "FACEBOOKADS").await;
    assert_ne!(
        datadog["ConnectionOptions"]["API_VERSION"]["Description"],
        facebook["ConnectionOptions"]["API_VERSION"]["Description"],
        "case two providers' API versions: each names its own product, got {} and {}",
        datadog["ConnectionOptions"]["API_VERSION"],
        facebook["ConnectionOptions"]["API_VERSION"]
    );
}

/// One row of the create-property table: a connector and a key its own product addresses an
/// account by.
struct PropertyRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The create property read.
    property: &'static str,
    /// Whether a create must carry it.
    required: bool,
    /// The position the connector's catalog presents it at.
    order: i64,
    /// The phase its value is supplied at: the authorization exchange for a property that
    /// exchange itself consumes, and the create for every other.
    phase: &'static str,
}

/// The phase a value the CALLER states on the create is supplied at.
const CONNECTION_CREATION: &str = "CONNECTION_CREATION";

/// The phase a value the connector's authorization exchange consumes is supplied at.
const AUTHENTICATION: &str = "AUTHENTICATION";

/// One row per shape of tenant key: a subdomain, an instance address, and the three keys one
/// product addresses a realm, an organization and a site by.
const PROPERTY_ROWS: &[PropertyRow] = &[
    PropertyRow {
        // The provider's own endpoints are addressed on this tenant's host, so the value is
        // read when the user is sent to the provider's authorization server.
        case: "the subdomain of a tenant",
        connection_type: "SALESFORCEMARKETINGCLOUD",
        property: "SUBDOMAIN",
        required: true,
        order: 1,
        phase: AUTHENTICATION,
    },
    PropertyRow {
        case: "the address of an instance",
        connection_type: "SERVICENOW",
        property: "INSTANCE_URL",
        required: true,
        order: 1,
        phase: CONNECTION_CREATION,
    },
    PropertyRow {
        case: "the realm of a commerce product, which addresses its provider's endpoints",
        connection_type: "SALESFORCECOMMERCECLOUD",
        property: "SHORT_CODE",
        required: true,
        order: 1,
        phase: AUTHENTICATION,
    },
    PropertyRow {
        case: "the organization of the same product",
        connection_type: "SALESFORCECOMMERCECLOUD",
        property: "ORGANIZATION_ID",
        required: true,
        order: 2,
        phase: CONNECTION_CREATION,
    },
    PropertyRow {
        case: "the site of the same product",
        connection_type: "SALESFORCECOMMERCECLOUD",
        property: "SITE_ID",
        required: true,
        order: 3,
        phase: CONNECTION_CREATION,
    },
    PropertyRow {
        case: "the business unit of a marketing product",
        connection_type: "SALESFORCEPARDOT",
        property: "PARDOT_BUSINESS_UNIT_ID",
        required: true,
        // Presented at the position that connector's own catalog lists it at, after the
        // address of the instance it reads and the environment it authorizes against.
        order: 3,
        phase: CONNECTION_CREATION,
    },
    PropertyRow {
        case: "the environment of a product that runs two, which decides its authorization \
               server",
        connection_type: "SALESFORCE",
        property: "SALESFORCE_ENVIRONMENT",
        required: true,
        order: 2,
        phase: AUTHENTICATION,
    },
];

/// A connector publishes the create properties ITS product addresses an account by, and no
/// other connector is answered with them.
#[tokio::test]
async fn a_connector_publishes_the_create_properties_its_product_addresses() {
    let router = emulator();

    for row in PROPERTY_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["ConnectionProperties"][row.property];
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.property),
            "case {case:?}: {} must publish {}, got {}",
            row.connection_type,
            row.property,
            read["ConnectionProperties"]
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected Required {}, got {descriptor}",
            row.required
        );
        assert_eq!(
            descriptor.get("Order").and_then(Value::as_i64),
            Some(row.order),
            "case {case:?}: a connector's own create property is presented at the position its \
             catalog lists it at, got {descriptor}"
        );
        assert_eq!(
            descriptor.get("Phase").and_then(Value::as_str),
            Some(row.phase),
            "case {case:?}: expected the phase {}, got {descriptor}",
            row.phase
        );

        // A key one connector publishes is answered for THAT connector: a relational engine
        // the catalog records no key of its own for carries none of them.
        let other = describe(&router, "MYSQL").await;
        assert!(
            other["ConnectionProperties"].get(row.property).is_none(),
            "case {case:?}: {} belongs to {}, so no other connector is answered with it, got {}",
            row.property,
            row.connection_type,
            other["ConnectionProperties"]
        );
    }
}

/// One row of the runtime-key table: a connector, the keys its Spark runtime addresses its
/// create properties by, and the property map that runtime therefore publishes.
struct RuntimeKeyRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The (create property, runtime key) pairs the Spark runtime renames.
    renamed: &'static [(&'static str, &'static str)],
}

/// One row per shape of rename: a document store whose driver names the store's address
/// itself, a second store reached the same way, a JDBC engine whose driver names its
/// encryption setting, and a connector whose properties every runtime addresses by the key
/// the create states them under.
const RUNTIME_KEY_ROWS: &[RuntimeKeyRow] = &[
    RuntimeKeyRow {
        case: "a document store whose driver names the store's address itself",
        connection_type: "MONGODB",
        renamed: &[("CONNECTION_URL", "connection.uri")],
    },
    RuntimeKeyRow {
        case: "a second document store reached the same way",
        connection_type: "DOCUMENTDB",
        renamed: &[("CONNECTION_URL", "connection.uri")],
    },
    RuntimeKeyRow {
        case: "a relational engine reached through this service's own JDBC driver",
        connection_type: "MYSQL",
        renamed: &[("HOST", "JDBC_CONNECTION_URL"), ("ENFORCE_SSL", "JDBC_ENFORCE_SSL")],
    },
    RuntimeKeyRow {
        case: "a relational engine whose driver names its encryption setting",
        connection_type: "AZURESQL",
        renamed: &[("JDBC_ENFORCE_SSL", "ssl")],
    },
    RuntimeKeyRow {
        case: "a SaaS source whose properties the runtime addresses as the create does",
        connection_type: "SALESFORCE",
        renamed: &[],
    },
];

/// The Spark runtime addresses a connection's create properties by the keys the DRIVER it
/// loads names, and the properties it renames are the ones reported as specific to that
/// runtime — a type that renames none reports no per-runtime property map at all.
#[tokio::test]
async fn a_runtime_addresses_a_connectors_properties_by_the_keys_it_names() {
    let router = emulator();

    for row in RUNTIME_KEY_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let overrides = &read["ComputeEnvironmentConfigurations"]["SPARK"]
            ["ConnectionPropertyNameOverrides"];
        // The overrides are keyed by the key the runtime addresses the value under, each
        // naming the create property it stands for.
        assert_eq!(
            keys_of(
                &read["ComputeEnvironmentConfigurations"]["SPARK"],
                "ConnectionPropertyNameOverrides"
            ),
            row.renamed
                .iter()
                .map(|(_, key)| (*key).to_string())
                .collect::<BTreeSet<String>>(),
            "case {case:?}: the Spark runtime renames the keys the connector's driver names, \
             got {overrides}"
        );
        for (property, key) in row.renamed {
            assert_eq!(
                overrides.get(key).and_then(Value::as_str),
                Some(*property),
                "case {case:?}: the Spark runtime addresses {property} as {key}, got {overrides}"
            );
        }

        let spark_properties = keys_of(&read, "SparkConnectionProperties");
        assert_eq!(
            spark_properties,
            row.renamed
                .iter()
                .map(|(_, key)| (*key).to_string())
                .collect::<BTreeSet<String>>(),
            "case {case:?}: the properties specific to the Spark runtime are the ones it names \
             itself, got {read}"
        );
        if row.renamed.is_empty() {
            assert!(
                read.get("SparkConnectionProperties").is_none(),
                "case {case:?}: a connector whose properties the runtime addresses as the create \
                 does reports no per-runtime property map, got {read}"
            );
        }
    }
}

/// One row of the published-text table: where a descriptor every connector carries lives, and
/// the label the catalog publishes for it.
struct LabelRow {
    /// What the row is about.
    case: &'static str,
    /// The member of the answer the descriptor lives in.
    member: &'static str,
    /// The key it is addressed by.
    key: &'static str,
    /// The label the catalog publishes.
    display_name: &'static str,
}

/// One row per abbreviation a key spells as a word: the two OAuth2 endpoints and the secret
/// the credentials may be held in.
const LABEL_ROWS: &[LabelRow] = &[
    LabelRow {
        case: "the provider's token endpoint",
        member: "OAuth2Properties",
        key: "TokenUrl",
        display_name: "Token URL",
    },
    LabelRow {
        case: "the provider's authorization endpoint",
        member: "OAuth2Properties",
        key: "AuthorizationCodeUrl",
        display_name: "Authorization Code URL",
    },
    LabelRow {
        case: "the URI the authorization server returns the user to",
        member: "OAuth2Properties",
        key: "RedirectUri",
        display_name: "Redirect URI",
    },
];

/// A key the catalog spells with an abbreviation is LABELLED with that abbreviation, however
/// the key spells it, and the secret a connection's credentials may be held in is published
/// with the label, prose and value form the catalog states for it.
#[tokio::test]
async fn a_published_label_carries_the_abbreviation_the_key_spells() {
    let router = emulator();
    let read = describe(&router, "SALESFORCE").await;

    for row in LABEL_ROWS {
        let case = row.case;
        let descriptor = &read["AuthenticationConfiguration"][row.member][row.key];
        assert_eq!(
            descriptor.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the label {:?}, got {descriptor}",
            row.display_name
        );
    }

    let secret = &read["AuthenticationConfiguration"]["SecretArn"];
    assert_eq!(
        secret.get("DisplayName").and_then(Value::as_str),
        Some("AWS Secret Manager ARN"),
        "case the stored secret: the label names what the caller picks, got {secret}"
    );
    assert_eq!(
        secret.get("Order").and_then(Value::as_i64),
        Some(3),
        "case the stored secret: it is presented at the position the catalog publishes it at, \
         got {secret}"
    );
    let validation = &secret["Validations"][0];
    assert_eq!(
        validation.get("Description").and_then(Value::as_str),
        Some("Entry must be in SecretsManager ARN format"),
        "case the stored secret: the validation states what the value must be, got {validation}"
    );
    let pattern = validation["Patterns"][0].as_str().unwrap_or_default();
    // The partitions the published form of a catalogued connector's secret ARN names, and the
    // service whose resource it is.
    for partition in ["aws", "aws-cn", "aws-us-gov", "aws-eusc"] {
        assert!(
            pattern.contains(&format!("{partition}|")) || pattern.contains(&format!("{partition})")),
            "case the stored secret: the published form must name the {partition} partition, got \
             {pattern:?}"
        );
    }
    assert!(
        pattern.contains("secretsmanager"),
        "case the stored secret: the published form is the form of a Secrets Manager ARN, got \
         {pattern:?}"
    );
}

/// A read of a CATALOGUED connector publishes the resource-retrieval flag beside the catalog's
/// three: the capability is recorded per type and published by both reads of it, so a read of
/// one type states it as the listing of every type does. (A LISTING's brief publishes the
/// catalog's record of it too, which `connection_type_publication_addresses.rs` pins.)
///
/// The rows span the families a catalogued connector is reached by: a SaaS source read with a
/// vendor token, two engines reached over JDBC, an Amazon Web Services service and a source the
/// catalog publishes as a database of its own.
#[tokio::test]
async fn a_catalogued_connector_publishes_the_resource_retrieval_flag() {
    let router = emulator();

    for connection_type in ["DATADOG", "MYSQL", "DYNAMODB", "NETWORK", "BIGQUERY"] {
        let read = describe(&router, connection_type).await;
        assert_eq!(
            read["Capabilities"]
                .get("SupportsResourceRetrieval")
                .and_then(Value::as_bool),
            Some(false),
            "case {connection_type}: a read publishes the catalog's record of whether the \
             connector retrieves the resources of its source, got {}",
            read["Capabilities"]
        );
    }
}

/// Every connector the catalog records a profile for is a type a connection can be CREATED
/// with, recorded once: a profile for a name outside the modelled `ConnectionType` enum would
/// be answered for no read at all, and a second profile of one name would shadow the first.
#[test]
fn every_recorded_connector_profile_names_one_connection_type() {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for profile in CONNECTOR_PROFILES {
        let connection_type = profile.connection_type;
        assert!(
            CONNECTION_TYPE_VALUES.contains(&connection_type),
            "case {connection_type}: the catalog records a connector for a type the model does \
             not declare"
        );
        assert!(
            seen.insert(connection_type),
            "case {connection_type}: the catalog records a second connector profile for a type \
             it already records"
        );
        assert_eq!(
            connector_profile(connection_type).map(|found| found.connection_type),
            Some(connection_type),
            "case {connection_type}: the lookup must answer the profile recorded for the type"
        );
    }
}
