// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the OAuth2 metadata a `DescribeConnectionType` answers for a
//! connection type the catalog publishes.
//!
//! The rule under test: every descriptor of a connection type's OAuth2 configuration is
//! published from the CATALOG — what the member itself is (its account, its label, the place in
//! the exchange its value travels in, the phase of the exchange that reads it) together with
//! what that connection type's own entry records about it (the provider's endpoints, the values
//! the member admits, the one it takes when a create states none, the form it is written in and
//! whether a create has to carry it) — and never composed from the documentation of the Smithy
//! member the value sits in. So the scopes an OAuth2 authorization asks for are published under
//! one label, as a value the caller states, travelling in the body of the exchange that asks for
//! them, for every connector; a published provider endpoint is reported at the phase of the
//! exchange that uses it whether the catalog publishes one address or several; and a connector's
//! own recorded descriptor states what its row records and leaves every other part of the
//! member as the configuration publishes it.
//!
//! The rows of each table differ along what the rule generalises over: how many addresses the
//! connector's row publishes for an endpoint (none, one, several), who supplies that address,
//! which grant its flow obtains a token by (the authorization-code leg, the client-credentials
//! exchange), whether its row records a form, a requirement or a prompt of its own, and whether
//! the catalog publishes the connector under a vendor id or by the protocol it speaks.
//!
//! The members read (`AuthenticationConfiguration$OAuth2Properties`,
//! `$CustomAuthenticationProperties`, `ConnectorAuthenticationConfiguration`,
//! `ConnectionProperties`) and the per-property fields (`Name`, `Description`, `Required`,
//! `DefaultValue`, `AllowedValues`, `PropertyTypes`, `Validations`, `ConditionallyRequired`) are
//! the modelled ones (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration")`).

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

/// The label the catalog publishes the scopes of an OAuth2 authorization under: the member's
/// own name, which is the name the model binds the value under.
const OAUTH_SCOPES_DISPLAY_NAME: &str = "Scope";

/// What a scope IS, as the catalog publishes the account of it: one account wherever this
/// document reports the scopes, because the two keys name one value.
const SCOPE_DESCRIPTION: &str =
    "Scopes further define the type of protected resources that the connected app can access. \
     You assign scopes to a connected app when you build it, and they're included with the \
     OAuth2 tokens during the authorization flow.";

/// The same account as the analytics suite's own entry records it: the connector's own account of
/// a member is published over the shared one, and this one opens on the PHASES its provider names
/// the access by.
const ADOBE_SCOPE_DESCRIPTION: &str =
    "Phases further define the type of protected resources that the connected app can access. \
     You assign scopes to a connected app when you build it, and they're included with the \
     OAuth2 tokens during the authorization flow.";

/// What the catalog states a scope IS for `connection_type`: the one account every connector
/// authorized through an OAuth2 authorization server publishes, and the connector's own where its
/// entry records one.
fn published_scope_description(connection_type: &str) -> &'static str {
    match connection_type {
        "ADOBEANALYTICS" => ADOBE_SCOPE_DESCRIPTION,
        _ => SCOPE_DESCRIPTION,
    }
}

/// The phase of the connection's life the authorization exchange itself is.
const AUTHENTICATION: &str = "AUTHENTICATION";

/// The phase a value the connection carries from its creation is supplied at.
const CONNECTION_CREATION: &str = "CONNECTION_CREATION";

/// Where the token exchange carries the values it posts.
const BODY: &str = "BODY";

/// One connection type whose scopes this table reads: the access its own entry records for its
/// token, which is the value the descriptor takes when a create states none, and what that
/// entry publishes about the member itself.
struct ScopeRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The scopes that connector's own entry records, or `None` where it records none.
    scope: Option<&'static str>,
    /// The label that entry publishes the member under: the member's own name unless the row
    /// records the label the catalog gives the OAuth scopes.
    display_name: &'static str,
    /// Who supplies the value, as that entry publishes it: recorded per connector, which is why
    /// a row publishing an access still states the access the CALLER may ask for instead.
    supplied_by: &'static str,
}

/// The label the catalog publishes those scopes under for a connector whose row records one:
/// the scopes of an OAuth2 authorization, named as the catalog names them.
const RECORDED_OAUTH_SCOPES_DISPLAY_NAME: &str = "OAuth Scopes";

/// The service, which fills the value into the exchange for the caller to read.
const READ_ONLY: &str = "READ_ONLY";

/// One row per shape of recorded scope: a provider that separates its scopes with commas, one
/// that separates them with spaces, one whose scopes are a single word, a table catalog whose
/// exchange authorizes the client application rather than a user, a connector published by the
/// protocol it speaks, and two the catalog records no scopes at all for.
const SCOPE_ROWS: &[ScopeRow] = &[
    ScopeRow {
        case: "a suite whose provider separates its scopes with commas",
        connection_type: "ADOBEANALYTICS",
        scope: Some(
            "openid,read_organizations,additional_info.projectedProductContext,\
             additional_info.job_function",
        ),
        display_name: OAUTH_SCOPES_DISPLAY_NAME,
        supplied_by: READ_ONLY,
    },
    ScopeRow {
        case: "a platform whose provider separates its scopes with spaces",
        connection_type: "ZENDESK",
        scope: Some("read write"),
        display_name: OAUTH_SCOPES_DISPLAY_NAME,
        supplied_by: READ_ONLY,
    },
    ScopeRow {
        case: "a sales platform whose access is one word",
        connection_type: "PIPEDRIVE",
        scope: Some("base"),
        display_name: OAUTH_SCOPES_DISPLAY_NAME,
        supplied_by: READ_ONLY,
    },
    ScopeRow {
        case: "a table catalog whose exchange authorizes the client application",
        connection_type: "DATABRICKSICEBERGRESTCATALOG",
        scope: Some("all-apis"),
        // This row records the label the access is published under, over the member's own name.
        display_name: RECORDED_OAUTH_SCOPES_DISPLAY_NAME,
        supplied_by: READ_ONLY,
    },
    ScopeRow {
        case: "a connector the catalog publishes by the protocol it speaks",
        connection_type: "XERO",
        scope: Some(
            "offline_access accounting.settings.read accounting.contacts.read \
             accounting.transactions.read accounting.reports.read",
        ),
        display_name: OAUTH_SCOPES_DISPLAY_NAME,
        supplied_by: READ_ONLY,
    },
    ScopeRow {
        case: "a platform whose entry records no scopes",
        connection_type: "ZOOM",
        scope: None,
        display_name: OAUTH_SCOPES_DISPLAY_NAME,
        supplied_by: READ_ONLY,
    },
    ScopeRow {
        case: "a catalog server whose entry records no scopes",
        connection_type: "ICEBERGRESTCATALOG",
        scope: None,
        display_name: RECORDED_OAUTH_SCOPES_DISPLAY_NAME,
        supplied_by: READ_ONLY,
    },
];

/// The scopes of an OAuth2 connection type are published as the catalog publishes that member —
/// one account of what a scope is, travelling in the body of the exchange that asks for it, under
/// the label and as the kind of value that connector's own entry records — with the access the
/// connection type's own entry records as the value it takes when a create states none.
#[tokio::test]
async fn the_scopes_of_an_oauth2_type_are_published_as_the_catalog_publishes_the_member() {
    let router = emulator();

    for row in SCOPE_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let scope = &read["AuthenticationConfiguration"]["OAuth2Properties"]["Scope"];
        // Who supplies the value and the label it is published under are what that entry
        // records for the member.
        let supplied_by = row.supplied_by;
        assert_eq!(
            scope.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the label the catalog publishes the scopes under, got {scope}"
        );
        assert_eq!(
            scope.get("Description").and_then(Value::as_str),
            Some(published_scope_description(row.connection_type)),
            "case {case:?}: expected the catalog's account of what a scope is, got {scope}"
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
        assert_eq!(
            scope.get("PropertyLocation").and_then(Value::as_str),
            Some(BODY),
            "case {case:?}: the scopes travel in the body of the exchange that asks for them, \
             got {scope}"
        );
        assert_eq!(
            scope.get("Phase").and_then(Value::as_str),
            Some(AUTHENTICATION),
            "case {case:?}: the scopes are read in the authorization exchange, got {scope}"
        );
        assert_eq!(
            scope.get("DefaultValue").and_then(Value::as_str),
            row.scope,
            "case {case:?}: expected the access this entry records, got {scope}"
        );
    }
}

/// One connection type whose authorization endpoint this table reads: how many addresses its own
/// entry publishes for it, and what that makes of the descriptor.
struct EndpointRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The addresses its entry publishes, in the order the catalog lists them.
    addresses: &'static [&'static str],
    /// How the value is supplied, which follows how many addresses the entry publishes unless
    /// the connector's own row records otherwise.
    property_type: &'static str,
}

/// One row per shape of published authorization endpoint: a provider that runs one server per
/// REGION of the product, one that runs one per ENVIRONMENT, one that runs a single server, and
/// one that runs one per release of its API.
const ENDPOINT_ROWS: &[EndpointRow] = &[
    EndpointRow {
        case: "a provider that runs one authorization server per region",
        connection_type: "INTERCOM",
        addresses: &[
            "https://app.intercom.com/oauth",
            "https://app.eu.intercom.com/oauth",
            "https://app.au.intercom.com/oauth",
        ],
        property_type: "USER_INPUT",
    },
    EndpointRow {
        case: "a provider that runs one per environment of the product",
        connection_type: "DOCUSIGNMONITOR",
        addresses: &[
            "https://account.docusign.com/oauth/auth",
            "https://account-d.docusign.com/oauth/auth",
        ],
        property_type: "USER_INPUT",
    },
    EndpointRow {
        case: "a provider that runs a single authorization server",
        connection_type: "PIPEDRIVE",
        addresses: &["https://oauth.pipedrive.com/oauth/authorize"],
        property_type: "READ_ONLY",
    },
    EndpointRow {
        case: "a provider that runs one per release of its API",
        connection_type: "FACEBOOKADS",
        addresses: &[
            "https://www.facebook.com/v17.0/dialog/oauth",
            "https://www.facebook.com/v18.0/dialog/oauth",
            "https://www.facebook.com/v19.0/dialog/oauth",
            "https://www.facebook.com/v20.0/dialog/oauth",
            "https://www.facebook.com/v21.0/dialog/oauth",
        ],
        property_type: "USER_INPUT",
    },
];

/// A published authorization endpoint is read in the AUTHORIZATION EXCHANGE itself — the phase of
/// the exchange that uses the address — however many addresses the connection type's own entry
/// publishes for it, and the addresses it publishes are the ones the descriptor admits.
#[tokio::test]
async fn a_published_authorization_endpoint_is_read_in_the_authorization_exchange() {
    let router = emulator();

    for row in ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let endpoint =
            &read["AuthenticationConfiguration"]["OAuth2Properties"]["AuthorizationCodeUrl"];
        let admitted: Vec<String> = endpoint["AllowedValues"]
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
            row.addresses
                .iter()
                .map(|address| (*address).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the addresses this entry publishes, got {endpoint}"
        );
        assert_eq!(
            endpoint.get("DefaultValue").and_then(Value::as_str),
            row.addresses.first().copied(),
            "case {case:?}: expected the first published address as the value a create that \
             states none reaches, got {endpoint}"
        );
        assert_eq!(
            endpoint.get("Phase").and_then(Value::as_str),
            Some(AUTHENTICATION),
            "case {case:?}: a published authorization endpoint is read in the authorization \
             exchange, got {endpoint}"
        );
        assert_eq!(
            endpoint.get("PropertyType").and_then(Value::as_str),
            Some(row.property_type),
            "case {case:?}: expected the address supplied as {:?}, got {endpoint}",
            row.property_type
        );
        // The token endpoint, by contrast, is a value the connection carries from its creation,
        // whoever supplies it.
        let token_url = &read["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"];
        assert_eq!(
            token_url.get("Phase").and_then(Value::as_str),
            Some(CONNECTION_CREATION),
            "case {case:?}: the token endpoint is carried from the connection's creation, got \
             {token_url}"
        );
    }
}

/// One address the form a connector's row records admits or rejects.
const INTERCOM_ADDRESSES: &[(&str, bool)] = &[
    ("https://app.intercom.com/oauth", true),
    ("https://app.eu.intercom.com/oauth", true),
    ("https://app.au.intercom.com/oauth", true),
    ("https://app.jp.intercom.com/oauth", false),
    ("http://app.intercom.com/oauth", false),
];

/// One address the form the rows of the Google products record admits or rejects.
const GOOGLE_TOKEN_URLS: &[(&str, bool)] = &[
    ("https://oauth2.googleapis.com/token", true),
    ("https://oauth2.googleapis.com/token/v2", false),
    ("http://oauth2.googleapis.com/token", false),
    ("https://accounts.google.com/o/oauth2/token", false),
];

/// What a form the catalog publishes as a pattern requires of the value.
const PUBLISHED_FORM_VALIDATION: &str = "Entry must match the regular expression.";

/// What the form the rows of the Google products record requires of the value, as those rows
/// word it: a valid token URL of that provider.
const GOOGLE_TOKEN_URL_VALIDATION: &str = "entry must be a valid Google token url";

/// One row of the recorded-form table: what the row is about, the type read, the member whose
/// endpoint it reads, what the published form requires of the value, and the addresses it is
/// read against.
type FormRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, bool)],
);

/// A connection type whose entry records a REQUIREMENT and a FORM for one of its endpoints is
/// published with both, beside the parts of the member the configuration publishes: the label,
/// the addresses it admits and the phase it is read at are not restated by the row that records a
/// form.
#[tokio::test]
async fn an_endpoint_whose_entry_records_a_form_keeps_what_the_configuration_publishes() {
    let router = emulator();

    let rows: &[FormRow] = &[
        (
            "the authorization endpoint of a provider served per region",
            "INTERCOM",
            "AuthorizationCodeUrl",
            PUBLISHED_FORM_VALIDATION,
            INTERCOM_ADDRESSES,
        ),
        (
            "the token endpoint of one vendor's ads connector",
            "GOOGLEADS",
            "TokenUrl",
            GOOGLE_TOKEN_URL_VALIDATION,
            GOOGLE_TOKEN_URLS,
        ),
        (
            "the token endpoint of that vendor's spreadsheet connector",
            "GOOGLESHEETS",
            "TokenUrl",
            GOOGLE_TOKEN_URL_VALIDATION,
            GOOGLE_TOKEN_URLS,
        ),
    ];
    for (case, connection_type, member, requires, addresses) in rows {
        let read = describe(&router, connection_type).await;
        let endpoint = &read["AuthenticationConfiguration"]["OAuth2Properties"][*member];
        assert_eq!(
            endpoint.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: an address this entry records as due of every create is published \
             required, got {endpoint}"
        );
        assert_eq!(
            endpoint.get("PropertyType").and_then(Value::as_str),
            Some("USER_INPUT"),
            "case {case:?}: an address the caller writes is published as the caller's, got \
             {endpoint}"
        );
        assert!(
            endpoint["AllowedValues"]
                .as_array()
                .is_some_and(|values| !values.is_empty()),
            "case {case:?}: the addresses this entry publishes are still admitted, got {endpoint}"
        );
        let validation = &endpoint["Validations"][0];
        assert_eq!(
            validation.get("ValidationType").and_then(Value::as_str),
            Some("REGEX"),
            "case {case:?}: the form is published as a pattern, got {endpoint}"
        );
        assert_eq!(
            validation.get("Description").and_then(Value::as_str),
            Some(*requires),
            "case {case:?}: expected what this entry's published form requires of the value, got \
             {endpoint}"
        );
        let patterns = string_list(validation, "Patterns");
        let pattern = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {case:?}: expected a pattern, got {patterns:?} ({error})")
        });
        for (address, admitted) in *addresses {
            assert_eq!(
                pattern.is_match(address).unwrap_or(false),
                *admitted,
                "case {case:?}: the published form must {} {address:?}, got {:?}",
                if *admitted { "admit" } else { "reject" },
                patterns[0]
            );
        }
    }
}

/// A credential a connection type's own entry defines the key of is published with the account
/// and under the label that entry records, and a member of its authorization exchange is due of
/// the creates that state the grant that exchange obtains its token by.
#[tokio::test]
async fn a_recorded_credential_and_exchange_member_are_published_from_the_entry() {
    let router = emulator();

    // The bearer token of each table catalog whose entry defines that key.
    for connection_type in [
        "ICEBERGRESTCATALOG",
        "DATABRICKSICEBERGRESTCATALOG",
        "SNOWFLAKEICEBERGRESTCATALOG",
    ] {
        let read = describe(&router, connection_type).await;
        let token = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
            ["BEARER_TOKEN"];
        assert_eq!(
            token.get("Description").and_then(Value::as_str),
            Some("Bearer token"),
            "case {connection_type}: expected the account this entry records of its credential, \
             got {token}"
        );
        assert_eq!(
            token.get("DisplayName").and_then(Value::as_str),
            Some("Bearer token"),
            "case {connection_type}: expected the label this entry records for it, got {token}"
        );
    }

    // The access an ads platform's exchange asks the provider for, which that platform's entry
    // records: due of the creates that state the grant its flow obtains a token by.
    let read = describe(&router, "FACEBOOKADS").await;
    let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
    let access_type = &oauth2["AccessType"];
    assert_eq!(
        access_type["ConditionallyRequired"][0]["OAuth2GrantType"].as_str(),
        Some("AUTHORIZATION_CODE"),
        "case FACEBOOKADS: the access is due of the grant this connector's flow uses, got \
         {access_type}"
    );
    assert_eq!(
        oauth2["Prompt"].get("DefaultValue").and_then(Value::as_str),
        Some("consent"),
        "case FACEBOOKADS: expected what that authorization server asks the user for, got {}",
        oauth2["Prompt"]
    );
    // And the credential of the caller's own connected app is due of a create that presents one
    // only where the provider issues an application the connection cannot be authorized without.
    for (connection_type, required) in [("GOOGLEADS", false), ("SNAPCHATADS", true)] {
        let read = describe(&router, connection_type).await;
        let secret = &read["AuthenticationConfiguration"]["OAuth2Properties"]
            ["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"];
        assert_eq!(
            secret.get("Required").and_then(Value::as_bool),
            Some(required),
            "case {connection_type}: expected the requirement this entry records for the \
             caller's own connected app, got {secret}"
        );
    }
}

/// A connection type the catalog records the endpoints of the provider's own authorization server
/// for is published as authorized THROUGH that server: its admitted authentication type, the
/// OAuth2 configuration of a create of it and the exchange its connector declares all follow from
/// the one recorded fact, rather than from the protocol the connector speaks.
#[tokio::test]
async fn a_type_recorded_with_an_authorization_server_is_published_as_authorized_through_it() {
    let router = emulator();

    // (case, the type read, the address its entry records for the provider's token endpoint)
    let rows = [
        (
            "a payroll platform read over its provider's API",
            "GUSTO",
            "https://api.gusto.com/oauth/token",
        ),
        (
            "an accounting platform read the same way",
            "XERO",
            "https://identity.xero.com/connect/token",
        ),
    ];
    for (case, connection_type, token_url) in rows {
        let read = describe(&router, connection_type).await;
        let configuration = &read["AuthenticationConfiguration"];
        assert_eq!(
            configuration["AuthenticationType"]["AllowedValues"][0]["Value"].as_str(),
            Some("OAUTH2"),
            "case {case:?}: expected the type authorized through the provider's own server, got \
             {configuration}"
        );
        assert_eq!(
            read["Capabilities"]["SupportedAuthenticationTypes"][0].as_str(),
            Some("OAUTH2"),
            "case {case:?}: the capabilities name the same authentication type, got {}",
            read["Capabilities"]
        );
        let oauth2 = &configuration["OAuth2Properties"];
        assert_eq!(
            oauth2["TokenUrl"].get("DefaultValue").and_then(Value::as_str),
            Some(token_url),
            "case {case:?}: expected the token endpoint this entry records, got {oauth2}"
        );
        assert_eq!(
            oauth2["Scope"].get("DisplayName").and_then(Value::as_str),
            Some(OAUTH_SCOPES_DISPLAY_NAME),
            "case {case:?}: the scopes of such a type are published like every other type's, got \
             {oauth2}"
        );
        // The exchange the CONNECTOR declares names the same endpoint, so the configuration and
        // the declaration it is composed from cannot disagree.
        let declared = &read["ConnectorAuthenticationConfiguration"]["OAuth2Properties"]
            ["AuthorizationCodeProperties"];
        assert_eq!(
            declared["TokenUrl"]["DefaultValue"].as_str(),
            Some(token_url),
            "case {case:?}: the declared exchange names the endpoint the configuration does, got \
             {declared}"
        );
    }
}
