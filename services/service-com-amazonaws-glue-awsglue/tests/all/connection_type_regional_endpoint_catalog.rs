// SPDX-License-Identifier: CC0-1.0

//! Every ADDRESS a connector's provider runs its authorization server at, and the per-connector
//! detail published beside it: the scopes its token is asked for, what each credential and
//! option of it is and the label it carries, and the stored secret a create may hold them in.
//!
//! The rule under test: `DescribeConnectionType` answers one connection type from the catalog
//! entry recorded for THAT connector, so every address its provider serves the authorization
//! exchange at is published — one per region of the product or per release of the provider's
//! API — each under what the catalog records that address to be, with the requirement, the form
//! and the supplier that connector's own row records; a member no row records anything of stays
//! as the descriptor every connector reached the same way carries. A read that answered one
//! address, one scope list or one label for every connector would offer a client an endpoint its
//! own workspace is not served at.
//!
//! The rows differ along what the rule generalises over: how many addresses a connector's row
//! records (one, two, three, five), what distinguishes them (the region of the product, the
//! release of the provider's API), who supplies the value (the caller or the service), whether a
//! create has to state it, whether the row records a form for it, and which member of the answer
//! the per-connector content sits in (`OAuth2Properties`, `CustomAuthenticationProperties`,
//! `BasicAuthenticationProperties`, `SecretArn`, `ConnectionOptions`, `ConnectionProperties`).
//! Each table carries a connector the issue these rows were recorded for does not cite, which is
//! what shows the shared descriptors are untouched where a row records nothing.
//!
//! The members read (`AuthenticationConfiguration` and its `OAuth2Properties`,
//! `CustomAuthenticationProperties`, `BasicAuthenticationProperties` and `SecretArn`,
//! `ConnectionOptions`, `ConnectionProperties`) and the per-property fields (`AllowedValues`,
//! `DefaultValue`, `Description`, `DisplayName`, `Required`, `ConditionallyRequired`,
//! `PropertyType`, `DataOperationScopes`, `Validations`) are the modelled ones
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

/// One connector's published authorization endpoint: every address its row records, what the
/// catalog records each of them to be, who supplies the value and whether a create has to state
/// one.
struct EndpointRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The addresses the catalog publishes, in the order it lists them, each with the account it
    /// publishes beside it.
    addresses: &'static [(&'static str, &'static str)],
    /// Who supplies the value: `"USER_INPUT"` where the caller picks one of the published
    /// addresses, `"READ_ONLY"` where the service supplies the one the catalog records.
    property_type: &'static str,
    /// Whether a create of such a connection has to state the address.
    required: bool,
}

/// One row per number of addresses a connector's row records and per thing that distinguishes
/// them: five releases of a provider's API, three regions of a product, two regions, and one
/// address the service supplies — the last of them a connector these rows were not recorded for,
/// which is what shows a row recording one address is unchanged.
const ENDPOINT_ROWS: &[EndpointRow] = &[
    EndpointRow {
        case: "one address per release of the provider's API",
        connection_type: "INSTAGRAMADS",
        addresses: &[
            (
                "https://api.instagram.com/oauth/authorize",
                "InstagramAds v17.0 auth code URL.",
            ),
            (
                "https://www.facebook.com/v18.0/dialog/oauth",
                "InstagramAds v18.0 auth code URL.",
            ),
            (
                "https://www.facebook.com/v19.0/dialog/oauth",
                "InstagramAds v19.0 auth code URL.",
            ),
            (
                "https://www.facebook.com/v20.0/dialog/oauth",
                "InstagramAds v20.0 auth code URL.",
            ),
            (
                "https://www.facebook.com/v21.0/dialog/oauth",
                "InstagramAds v21.0 auth code URL.",
            ),
        ],
        property_type: "USER_INPUT",
        required: false,
    },
    EndpointRow {
        case: "one address per region of the product, required of every create",
        connection_type: "INTERCOM",
        addresses: &[
            ("https://app.intercom.com/oauth", "Intercom auth code URL (US)."),
            (
                "https://app.eu.intercom.com/oauth",
                "Intercom auth code URL (EUROPE).",
            ),
            (
                "https://app.au.intercom.com/oauth",
                "Intercom auth code URL (AUSTRALIA).",
            ),
        ],
        property_type: "USER_INPUT",
        required: true,
    },
    EndpointRow {
        case: "two regions of the product",
        connection_type: "SMARTSHEET",
        addresses: &[
            (
                "https://app.smartsheet.com/b/authorize",
                "Smartsheet Authorization URL (US).",
            ),
            (
                "https://app.smartsheet.eu/b/authorize",
                "Smartsheet Authorization URL (EUROPE).",
            ),
        ],
        property_type: "USER_INPUT",
        required: false,
    },
    EndpointRow {
        case: "one address the caller states when the connection is created",
        connection_type: "SLACK",
        addresses: &[(
            "https://slack.com/oauth/v2/authorize",
            "Slack auth code URL.",
        )],
        property_type: "USER_INPUT",
        required: false,
    },
    EndpointRow {
        case: "one address the service supplies, on a connector no row of this table records",
        connection_type: "GITLAB",
        addresses: &[("https://gitlab.com/oauth/authorize", "GitLab auth code URL.")],
        property_type: "READ_ONLY",
        required: false,
    },
];

/// Every address a connector's row records is published as a value its authorization endpoint
/// admits, in the order the catalog lists them, each with that connector's own account of it,
/// and the first of them is the value the endpoint takes when a create states none.
#[tokio::test]
async fn every_published_authorization_address_of_a_connector_is_answered() {
    let router = emulator();

    for row in ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let endpoint =
            &read["AuthenticationConfiguration"]["OAuth2Properties"]["AuthorizationCodeUrl"];
        let published = endpoint["AllowedValues"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected the published addresses, got {endpoint}"));
        assert_eq!(
            published.len(),
            row.addresses.len(),
            "case {case:?}: expected {} published address(es), got {endpoint}",
            row.addresses.len()
        );
        for (position, (address, account)) in row.addresses.iter().enumerate() {
            let admitted = &published[position];
            assert_eq!(
                admitted.get("Value").and_then(Value::as_str),
                Some(*address),
                "case {case:?}: expected {address:?} at position {position}, got {admitted}"
            );
            assert_eq!(
                admitted.get("Description").and_then(Value::as_str),
                Some(*account),
                "case {case:?}: expected the account {account:?} of {address:?}, got {admitted}"
            );
        }
        assert_eq!(
            endpoint.get("DefaultValue").and_then(Value::as_str),
            Some(row.addresses[0].0),
            "case {case:?}: expected the first published address as the value the endpoint takes \
             when a create states none, got {endpoint}"
        );
        assert_eq!(
            endpoint.get("PropertyType").and_then(Value::as_str),
            Some(row.property_type),
            "case {case:?}: expected the address supplied as {:?}, got {endpoint}",
            row.property_type
        );
        assert_eq!(
            endpoint.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected Required {}, got {endpoint}",
            row.required
        );
    }
}

/// One address the form a connector's row records admits or rejects.
const INTERCOM_ADDRESSES: &[(&str, bool)] = &[
    ("https://app.intercom.com/oauth", true),
    ("https://app.eu.intercom.com/oauth", true),
    ("https://app.au.intercom.com/oauth", true),
    ("https://app.jp.intercom.com/oauth", false),
    ("https://app.intercom.com/oauth/authorize", false),
    ("http://app.intercom.com/oauth", false),
];

/// The form a connector's row records for its authorization endpoint is published as that
/// endpoint's validation and admits the addresses the row publishes and no other, while an
/// endpoint whose row records no form of its own carries none.
#[tokio::test]
async fn the_form_a_connectors_row_records_for_its_endpoint_is_published() {
    let router = emulator();

    let read = describe(&router, "INTERCOM").await;
    let endpoint = &read["AuthenticationConfiguration"]["OAuth2Properties"]["AuthorizationCodeUrl"];
    let validation = &endpoint["Validations"][0];
    assert_eq!(
        validation.get("Description").and_then(Value::as_str),
        Some("Entry must match the regular expression."),
        "case INTERCOM: expected the connector's own account of the form, got {endpoint}"
    );
    let patterns = string_list(validation, "Patterns");
    let pattern = Regex::new(&patterns[0]).unwrap_or_else(|error| {
        panic!("case INTERCOM: expected a pattern, got {patterns:?} ({error})")
    });
    for (address, admitted) in INTERCOM_ADDRESSES {
        assert_eq!(
            pattern.is_match(address).unwrap_or(false),
            *admitted,
            "case INTERCOM: the published form must {} {address:?}, got {:?}",
            if *admitted { "admit" } else { "reject" },
            patterns[0]
        );
    }

    for connection_type in ["SLACK", "SMARTSHEET"] {
        let read = describe(&router, connection_type).await;
        let endpoint =
            &read["AuthenticationConfiguration"]["OAuth2Properties"]["AuthorizationCodeUrl"];
        assert_eq!(
            endpoint["Validations"].as_array().map(Vec::len),
            Some(0),
            "case {connection_type}: a row recording no form of its own publishes none, got \
             {endpoint}"
        );
    }
}

/// The scopes a connector's token is asked for are the ones its own row records.
#[tokio::test]
async fn the_scopes_a_connectors_token_is_asked_for_are_its_own() {
    let router = emulator();

    // Each row is the scope list the connector's own catalog records, as its provider names the
    // scopes; the last is a connector these rows were not recorded for.
    let rows = [
        (
            "SLACK",
            "channels:history,groups:history,im:history,mpim:history,channels:read,groups:read,\
             im:read,mpim:read",
        ),
        ("SMARTSHEET", "READ_SHEETS,READ_EVENTS,WRITE_SHEETS"),
        ("GITLAB", "read_api"),
    ];
    for (connection_type, scope) in rows {
        let read = describe(&router, connection_type).await;
        let published = &read["AuthenticationConfiguration"]["OAuth2Properties"]["Scope"];
        assert_eq!(
            published.get("DefaultValue").and_then(Value::as_str),
            Some(scope),
            "case {connection_type}: expected the scopes the connector's row records, got \
             {published}"
        );
    }
}

/// A credential the connector itself defines the key of is published with that connector's own
/// account of it and under the label its row records, and the option a job reads its source
/// through with the versions that row admits.
#[tokio::test]
async fn a_connectors_own_credential_and_option_are_published_from_its_row() {
    let router = emulator();

    let read = describe(&router, "SENDGRID").await;
    let credential = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
        ["apiKey"];
    assert_eq!(
        credential.get("Description").and_then(Value::as_str),
        Some("Enter your SendGrid API key."),
        "case SENDGRID: expected the connector's own account of its key, got {credential}"
    );
    assert_eq!(
        credential.get("DisplayName").and_then(Value::as_str),
        Some("API Key"),
        "case SENDGRID: expected the label the connector's row records, got {credential}"
    );
    assert_eq!(
        credential.get("PropertyType").and_then(Value::as_str),
        Some("SECRET"),
        "case SENDGRID: the key its provider issues is a credential, got {credential}"
    );

    let version = &read["ConnectionOptions"]["API_VERSION"];
    assert_eq!(
        version["AllowedValues"][0].get("Value").and_then(Value::as_str),
        Some("v3"),
        "case SENDGRID: expected the one version the row admits, got {version}"
    );
    assert_eq!(
        version["AllowedValues"].as_array().map(Vec::len),
        Some(1),
        "case SENDGRID: expected exactly the versions the row admits, got {version}"
    );
    assert_eq!(
        version.get("DefaultValue").and_then(Value::as_str),
        Some("v3"),
        "case SENDGRID: expected the version a job reads through when it states none, got \
         {version}"
    );
    assert_eq!(
        version.get("Required").and_then(Value::as_bool),
        Some(true),
        "case SENDGRID: expected the version stated by every job, got {version}"
    );
    assert_eq!(
        string_list(version, "DataOperationScopes"),
        vec!["READ".to_string()],
        "case SENDGRID: expected the operations the option applies to, got {version}"
    );

    // A credential key the CONNECTOR itself defines is published under that key as the connector
    // writes it, where a row recording a label of its own (SENDGRID's, above) is published under
    // that label.
    let read = describe(&router, "FRESHSALES").await;
    let credential = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
        ["apiKey"];
    assert_eq!(
        credential.get("DisplayName").and_then(Value::as_str),
        Some("apiKey"),
        "case FRESHSALES: expected the key as the connector writes it, got {credential}"
    );
}

/// One stored-secret descriptor: the label a connector's row publishes the secret under, whether
/// a create of it has to name one, and what the form of its value requires.
struct SecretRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The label the catalog publishes the secret under.
    display_name: &'static str,
    /// Whether a create of such a connection has to name the secret.
    required: bool,
    /// What the published form requires of the value.
    validation: &'static str,
}

/// One row per thing a connector's row records about the stored secret: one recording its own
/// label, requirement and form, and two recording none of the three — a connector the catalog
/// publishes as a REST integration and one it catalogues itself. Whichever of the three a row
/// records, the value the form admits is the same one wherever the document reports it — the ARN
/// of a secret of the service that holds it — while what the form STATES of that value is
/// recorded per kind of connector beside the label.
const SECRET_ROWS: &[SecretRow] = &[
    SecretRow {
        case: "a row recording its own label, requirement and form",
        connection_type: "SENDGRID",
        display_name: "AWS Secret",
        required: true,
        validation: "Entry must be in SecretsManager ARN format",
    },
    SecretRow {
        case: "a connector published as a REST integration, whose row records none of the three",
        connection_type: "TYPEFORM",
        display_name: "AWS Secret",
        required: false,
        validation: "Entry must be in IAM ARN format",
    },
    SecretRow {
        case: "a connector the catalog catalogues itself, whose row records none of the three",
        connection_type: "FRESHSALES",
        display_name: "AWS Secret Manager ARN",
        required: false,
        validation: "Entry must be in SecretsManager ARN format",
    },
];

/// The secret a connection's credentials may be held in is published as the connector's own row
/// records it, and from the row of its kind of connector where that row records nothing.
#[tokio::test]
async fn the_stored_secret_is_published_from_the_connectors_own_row() {
    let router = emulator();

    for row in SECRET_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let secret = &read["AuthenticationConfiguration"]["SecretArn"];
        assert_eq!(
            secret.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the label {:?}, got {secret}",
            row.display_name
        );
        assert_eq!(
            secret.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected Required {}, got {secret}",
            row.required
        );
        let validation = &secret["Validations"][0];
        assert_eq!(
            validation.get("Description").and_then(Value::as_str),
            Some(row.validation),
            "case {case:?}: expected the form stated as {:?}, got {secret}",
            row.validation
        );
        let patterns = string_list(validation, "Patterns");
        let pattern = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {case:?}: expected a pattern, got {patterns:?} ({error})")
        });
        let secret_arn = "arn:aws:secretsmanager:us-east-1:000000000000:secret:glue";
        assert!(
            pattern.is_match(secret_arn).unwrap_or(false),
            "case {case:?}: the published form must admit {secret_arn:?}, got {:?}",
            patterns[0]
        );
        assert!(
            !pattern.is_match("arn:aws:s3:::glue").unwrap_or(true),
            "case {case:?}: the published form must reject an ARN that is no secret, got {:?}",
            patterns[0]
        );
    }
}

/// What the provider calls each half of an account's own credential is published from the
/// connector's own row, and the authentication types a connection may be created with in the
/// order that row lists them.
#[tokio::test]
async fn an_accounts_own_credential_is_published_in_the_connectors_words() {
    let router = emulator();

    let read = describe(&router, "SERVICENOW").await;
    let credentials = &read["AuthenticationConfiguration"]["BasicAuthenticationProperties"];
    // Each row is the half of the credential, what the connector's catalog states it is, and the
    // label that catalog publishes it under.
    let halves = [
        (
            "USERNAME",
            "ServiceNow Basic auth login username.",
            "ServiceNow Username",
        ),
        (
            "PASSWORD",
            "ServiceNow Basic auth login password.",
            "ServiceNow Password",
        ),
    ];
    for (key, description, display_name) in halves {
        let half = &credentials[key];
        assert_eq!(
            half.get("Description").and_then(Value::as_str),
            Some(description),
            "case SERVICENOW {key}: expected the connector's own account of the value, got {half}"
        );
        assert_eq!(
            half.get("DisplayName").and_then(Value::as_str),
            Some(display_name),
            "case SERVICENOW {key}: expected the label its row records, got {half}"
        );
    }
    let admitted = &read["AuthenticationConfiguration"]["AuthenticationType"]["AllowedValues"];
    let order: Vec<&str> = admitted
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.get("Value").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        order,
        vec!["OAUTH2", "BASIC"],
        "case SERVICENOW: expected the authentication types in the order the row lists them, got \
         {admitted}"
    );

    // A connector whose row records no account of an account's own credential publishes the one
    // every connector reached the same way carries.
    let read = describe(&router, "MYSQL").await;
    let half = &read["AuthenticationConfiguration"]["BasicAuthenticationProperties"]["PASSWORD"];
    assert_eq!(
        half.get("DisplayName").and_then(Value::as_str),
        Some("Password"),
        "case MYSQL: expected the label composed from the key, got {half}"
    );
}

/// A member of the OAuth2 configuration a connector's row records, and the cases its credentials
/// are due in: the access the exchange asks the provider for, what the authorization server
/// prompts the user for, and the credential of the caller's own connected app.
#[tokio::test]
async fn the_oauth2_members_a_connectors_row_records_are_published_for_it() {
    let router = emulator();

    let read = describe(&router, "SNAPCHATADS").await;
    let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
    let access_type = &oauth2["AccessType"];
    assert_eq!(
        access_type.get("DefaultValue").and_then(Value::as_str),
        Some("offline"),
        "case SNAPCHATADS: expected the access the exchange asks for, got {access_type}"
    );
    assert_eq!(
        access_type.get("PropertyType").and_then(Value::as_str),
        Some("READ_ONLY"),
        "case SNAPCHATADS: the access is published by the service and read by the caller, got \
         {access_type}"
    );
    assert_eq!(
        oauth2["Prompt"].get("DefaultValue").and_then(Value::as_str),
        Some("consent"),
        "case SNAPCHATADS: expected what the authorization server prompts the user for, got {}",
        oauth2["Prompt"]
    );
    assert_eq!(
        oauth2["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"]
            .get("Required")
            .and_then(Value::as_bool),
        Some(true),
        "case SNAPCHATADS: expected the credential of the caller's own connected app required, \
         got {}",
        oauth2["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"]
    );
    assert_eq!(
        oauth2["ACCESS_TOKEN"]["ConditionallyRequired"][0]["OAuth2GrantType"].as_str(),
        Some("AUTHORIZATION_CODE"),
        "case SNAPCHATADS: expected the token due of the grant the connector's flow uses, got {}",
        oauth2["ACCESS_TOKEN"]
    );
    assert_eq!(
        oauth2["AuthorizationCodeUrl"]
            .get("Description")
            .and_then(Value::as_str),
        Some("Snapchat Ads Production auth code URL."),
        "case SNAPCHATADS: expected the connector's own account of the endpoint, got {}",
        oauth2["AuthorizationCodeUrl"]
    );

    // A connector whose row records no access type publishes none, and is prompted for with the
    // consent every authorization server that records no prompt of its own is asked for.
    let read = describe(&router, "GITLAB").await;
    let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
    assert!(
        oauth2.get("AccessType").is_none(),
        "case GITLAB: a row recording no access type publishes none, got {oauth2}"
    );
    assert_eq!(
        oauth2["Prompt"].get("DefaultValue").and_then(Value::as_str),
        Some("consent"),
        "case GITLAB: a row recording no prompt of its own asks for the user's consent, got {}",
        oauth2["Prompt"]
    );
}

/// One create property a table catalog read over the Iceberg REST protocol publishes.
const ICEBERG_REST_CATALOG_PROPERTIES: &[&str] = &[
    "WAREHOUSE",
    "SOURCE_CATALOG_LIST",
    "CATALOG_CASING_FILTER",
    "CREDENTIAL_VENDING_MODE",
    "CUSTOM_CERT_S3_LOCATION",
    "PROXY_HOST",
    "PROXY_PORT",
    "PROXY_MODE",
    "PROXY_PROTOCOL",
];

/// One address the form the table catalog's row records for its token endpoint admits or
/// rejects: the catalog's own server, named by host and port or by host alone, and a value that
/// is no address at all.
const ICEBERG_REST_TOKEN_URLS: &[(&str, bool)] = &[
    ("https://catalog.example.com/v1/oauth/tokens", true),
    ("http://catalog.example.com:8181/v1/oauth/tokens", true),
    ("https://catalog.example.com", true),
    ("ftp://catalog.example.com/v1/oauth/tokens", false),
    ("catalog.example.com", false),
];

/// The table catalog reached over the Iceberg REST protocol is answered from its own row: the
/// bearer token its API is called with, the grant its token is obtained by, the scopes the caller
/// states for it, the form its token endpoint is written in, and the properties a create of it
/// states.
#[tokio::test]
async fn the_table_catalog_is_answered_from_its_own_row() {
    let router = emulator();

    let read = describe(&router, "ICEBERGRESTCATALOG").await;
    let token = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
        ["BEARER_TOKEN"];
    assert_eq!(
        token.get("PropertyType").and_then(Value::as_str),
        Some("SECRET"),
        "case ICEBERGRESTCATALOG: the bearer token is a credential, got {token}"
    );
    assert_eq!(
        token.get("Required").and_then(Value::as_bool),
        Some(true),
        "case ICEBERGRESTCATALOG: the bearer token is due of a create that states it, got {token}"
    );

    let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
    let scope = &oauth2["Scope"];
    assert_eq!(
        scope.get("PropertyType").and_then(Value::as_str),
        Some("READ_ONLY"),
        "case ICEBERGRESTCATALOG: the access the catalog's token is asked for is the \
         connector's own, so the caller reads it, got {scope}"
    );
    assert_eq!(
        scope["ConditionallyRequired"][0]["OAuth2GrantType"].as_str(),
        Some("CLIENT_CREDENTIALS"),
        "case ICEBERGRESTCATALOG: expected the grant the catalog's own flow uses, got {scope}"
    );

    let endpoint = &oauth2["TokenUrl"];
    let validation = &endpoint["Validations"][0];
    assert_eq!(
        validation.get("Description").and_then(Value::as_str),
        Some("Entry must match the regular expression."),
        "case ICEBERGRESTCATALOG: expected the row's own account of the form, got {endpoint}"
    );
    let patterns = string_list(validation, "Patterns");
    let pattern = Regex::new(&patterns[0]).unwrap_or_else(|error| {
        panic!("case ICEBERGRESTCATALOG: expected a pattern, got {patterns:?} ({error})")
    });
    for (address, admitted) in ICEBERG_REST_TOKEN_URLS {
        assert_eq!(
            pattern.is_match(address).unwrap_or(false),
            *admitted,
            "case ICEBERGRESTCATALOG: the published form must {} {address:?}, got {:?}",
            if *admitted { "admit" } else { "reject" },
            patterns[0]
        );
    }

    for property in ICEBERG_REST_CATALOG_PROPERTIES {
        assert_eq!(
            read["ConnectionProperties"][property]
                .get("Name")
                .and_then(Value::as_str),
            Some(*property),
            "case ICEBERGRESTCATALOG: expected the row's own {property} property, got {}",
            read["ConnectionProperties"]
        );
    }
}
