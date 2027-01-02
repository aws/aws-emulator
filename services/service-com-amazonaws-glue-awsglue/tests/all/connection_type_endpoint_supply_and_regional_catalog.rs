// SPDX-License-Identifier: CC0-1.0

//! WHAT a connector's catalog publishes for the addresses of its provider's authorization
//! server, for the access its token is asked for, and for the entity a job names.
//!
//! The rule under test: `DescribeConnectionType` answers one connection type from the catalog
//! entry recorded for THAT connector, so a provider that runs its authorization server once per
//! region or environment of the product publishes EVERY one of those addresses as a value the
//! endpoint admits — the first of them being what a create that states none is served with — and
//! who supplies the value, whether a create must carry it and the form it must take are what the
//! connector's own row records, not what the shape of the shared descriptor would imply. The
//! access a connector's token is asked for is the CONNECTOR's own, so the caller reads it whether
//! or not the row records an access. The ENTITY a job names is an entity of THAT product, so a
//! connector the catalog catalogues itself describes the option naming the product, and the
//! catalog publishes a form for that option only where the connector's row records one.
//!
//! The rows differ along what the rule generalises over: how many addresses a connector's row
//! records (none, one, two, five), what distinguishes them (the data centre of the product, the
//! environment, the release of the provider's API), who supplies the value, whether a create has
//! to state it, whether the row records a form for it, whether the row records an access for its
//! token, and whether the connector is catalogued or published by the protocol it speaks. Each
//! table carries a connector the recordings behind these rows do not cite.
//!
//! The members read (`AuthenticationConfiguration` and its `OAuth2Properties` and `SecretArn`,
//! `ConnectionOptions`) and the per-property fields (`AllowedValues`, `DefaultValue`,
//! `Description`, `Required`, `PropertyType`, `PropertyTypes`, `DataOperationScopes`,
//! `Validations`) are the modelled ones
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

/// One endpoint of one connector's authorization exchange, as the catalog publishes it.
struct EndpointRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The member the endpoint is published under.
    member: &'static str,
    /// The addresses the catalog publishes as the values the property admits, in the order it
    /// lists them — empty where the catalog publishes none and the caller writes the address out.
    addresses: &'static [&'static str],
    /// Who supplies the value (`Property$PropertyType`).
    supplied_by: &'static str,
    /// Whether a create of such a connection has to state the address.
    required: bool,
}

/// The rows: the two endpoints of connectors whose providers run one authorization server per
/// data centre, per environment, per release of the API, and one for every account, beside a
/// connector the catalog publishes by the protocol it speaks and one it publishes no address for
/// at all.
const ENDPOINT_ROWS: &[EndpointRow] = &[
    EndpointRow {
        case: "a CRM whose provider runs its authorization server once per data centre",
        connection_type: "ZOHOCRM",
        member: "AuthorizationCodeUrl",
        addresses: &[
            "https://accounts.zoho.com/oauth/v2/auth?access_type=offline",
            "https://accounts.zoho.eu/oauth/v2/auth?access_type=offline",
            "https://accounts.zoho.in/oauth/v2/auth?access_type=offline",
            "https://accounts.zoho.com.au/oauth/v2/auth?access_type=offline",
            "https://accounts.zoho.jp/oauth/v2/auth?access_type=offline",
        ],
        supplied_by: "USER_INPUT",
        required: false,
    },
    EndpointRow {
        case: "the token endpoints of those same five data centres",
        connection_type: "ZOHOCRM",
        member: "TokenUrl",
        addresses: &[
            "https://accounts.zoho.com/oauth/v2/token",
            "https://accounts.zoho.eu/oauth/v2/token",
            "https://accounts.zoho.in/oauth/v2/token",
            "https://accounts.zoho.com.au/oauth/v2/token",
            "https://accounts.zoho.jp/oauth/v2/token",
        ],
        supplied_by: "USER_INPUT",
        required: true,
    },
    EndpointRow {
        case: "a meetings platform whose provider runs one authorization server for everyone",
        connection_type: "ZOOM",
        member: "AuthorizationCodeUrl",
        addresses: &["https://zoom.us/oauth/authorize"],
        supplied_by: "USER_INPUT",
        required: false,
    },
    EndpointRow {
        case: "the token endpoint of that same server",
        connection_type: "ZOOM",
        member: "TokenUrl",
        addresses: &["https://zoom.us/oauth/token"],
        supplied_by: "USER_INPUT",
        required: true,
    },
    EndpointRow {
        case: "a product whose provider runs one authorization server per environment",
        connection_type: "SALESFORCE",
        member: "TokenUrl",
        addresses: &[
            "https://login.salesforce.com/services/oauth2/token",
            "https://test.salesforce.com/services/oauth2/token",
        ],
        supplied_by: "USER_INPUT",
        required: false,
    },
    EndpointRow {
        case: "a product whose provider runs one authorization server per release of its API",
        connection_type: "FACEBOOKADS",
        member: "AuthorizationCodeUrl",
        addresses: &[
            "https://www.facebook.com/v17.0/dialog/oauth",
            "https://www.facebook.com/v18.0/dialog/oauth",
            "https://www.facebook.com/v19.0/dialog/oauth",
            "https://www.facebook.com/v20.0/dialog/oauth",
            "https://www.facebook.com/v21.0/dialog/oauth",
        ],
        supplied_by: "USER_INPUT",
        required: false,
    },
    EndpointRow {
        case: "a lakehouse whose token endpoint is its own workspace's, published nowhere",
        connection_type: "DATABRICKS",
        member: "TokenUrl",
        addresses: &[],
        supplied_by: "USER_INPUT",
        required: true,
    },
    EndpointRow {
        case: "an analytics suite whose row records nothing about the server the user is sent \
               to, which the service supplies",
        connection_type: "ADOBEANALYTICS",
        member: "AuthorizationCodeUrl",
        addresses: &["https://ims-na1.adobelogin.com/ims/authorize/v2"],
        supplied_by: "READ_ONLY",
        required: false,
    },
];

/// Every address the catalog publishes for an endpoint is a value that endpoint ADMITS, the first
/// of them is the value a create that states none is served with, and who supplies it and whether
/// a create must carry it are what the connector's own row records: a client whose account lives
/// outside the provider's first data centre can pick the address its own account is served at.
#[tokio::test]
async fn every_published_address_is_a_value_the_endpoint_admits() {
    let router = emulator();

    for row in ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let endpoint = &read["AuthenticationConfiguration"]["OAuth2Properties"][row.member];
        let admitted: Vec<String> = endpoint["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .map(|value| value["Value"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<String> = row.addresses.iter().map(|a| (*a).to_string()).collect();
        assert_eq!(
            admitted, expected,
            "case {case:?}: expected {}.{} to admit {expected:?}, got {endpoint}",
            row.connection_type, row.member
        );
        assert_eq!(
            endpoint["DefaultValue"].as_str(),
            row.addresses.first().copied(),
            "case {case:?}: the first published address is what a create that states none is \
             served with, got {endpoint}"
        );
        assert_eq!(
            endpoint["PropertyType"].as_str(),
            Some(row.supplied_by),
            "case {case:?}: expected {}.{} supplied as {}, got {endpoint}",
            row.connection_type,
            row.member,
            row.supplied_by
        );
        assert_eq!(
            string_list(endpoint, "PropertyTypes"),
            vec![row.supplied_by.to_string()],
            "case {case:?}: the descriptor states the one type it is supplied as, got {endpoint}"
        );
        assert_eq!(
            endpoint["Required"].as_bool(),
            Some(row.required),
            "case {case:?}: expected a create to carry {}.{}: {}, got {endpoint}",
            row.connection_type,
            row.member,
            row.required
        );
    }
}

/// A connector published BY THE PROTOCOL it speaks is reached at the address the SERVICE fills
/// into its own request configuration, so the published address is the one value it admits and the
/// caller only reads it — one more shape of publication the rows above do not cover.
#[tokio::test]
async fn a_connector_published_by_its_protocol_is_reached_at_the_address_the_service_fills_in() {
    let router = emulator();

    // (the type, the endpoint member its row publishes an address for)
    for (case, member) in [
        ("BITBUCKET", "AuthorizationCodeUrl"),
        ("BITBUCKET", "TokenUrl"),
        ("CONTENTFUL", "AuthorizationCodeUrl"),
    ] {
        let read = describe(&router, case).await;
        let endpoint = &read["AuthenticationConfiguration"]["OAuth2Properties"][member];
        assert_eq!(
            endpoint["PropertyType"].as_str(),
            Some("READ_ONLY"),
            "case {case}: {member} is the address this service fills in, got {endpoint}"
        );
        assert!(
            endpoint["DefaultValue"].as_str().is_some(),
            "case {case}: the service supplies the address it fills in, got {endpoint}"
        );
    }
}

/// The form a published address must take is the one the connector's own row records, and a row
/// that records none publishes no form at all: a client told what a token URL must look like is
/// told the rule that connector's provider enforces, not a pattern every address would pass.
#[tokio::test]
async fn a_published_address_carries_the_form_its_own_row_records() {
    let router = emulator();

    // (case, the type, the member, the address the form must admit, one it must reject) —
    // `None` for a row that records no form.
    let rows = [
        (
            "a meetings platform whose authorize endpoint is one address",
            "ZOOM",
            "AuthorizationCodeUrl",
            Some((
                "https://zoom.us/oauth/authorize",
                "https://zoom.us/oauth/token",
            )),
        ),
        (
            "the token endpoint of that same platform",
            "ZOOM",
            "TokenUrl",
            Some((
                "https://zoom.us/oauth/token",
                "https://zoom.us/oauth/authorize",
            )),
        ),
        (
            "a CRM whose row records no form for either endpoint",
            "ZOHOCRM",
            "TokenUrl",
            None,
        ),
        (
            "the authorize endpoint of that same CRM",
            "ZOHOCRM",
            "AuthorizationCodeUrl",
            None,
        ),
    ];
    for (case, connection_type, member, form) in rows {
        let read = describe(&router, connection_type).await;
        let endpoint = &read["AuthenticationConfiguration"]["OAuth2Properties"][member];
        let validations = endpoint["Validations"].as_array().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: every descriptor carries its validations, got {endpoint}")
        });
        let Some((admits, rejects)) = form else {
            assert!(
                validations.is_empty(),
                "case {case:?}: a row recording no form publishes none, got {endpoint}"
            );
            continue;
        };
        assert_eq!(
            validations.len(),
            1,
            "case {case:?}: the row records one form for this address, got {endpoint}"
        );
        assert_eq!(
            validations[0]["ValidationType"].as_str(),
            Some("REGEX"),
            "case {case:?}: a published form is a pattern, got {endpoint}"
        );
        let patterns = string_list(&validations[0], "Patterns");
        let pattern = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {case:?}: the published pattern must compile, got {patterns:?}: {error}")
        });
        assert!(
            pattern.is_match(admits).unwrap_or(false),
            "case {case:?}: the published form must admit {admits:?}, got {patterns:?}"
        );
        assert!(
            !pattern.is_match(rejects).unwrap_or(true),
            "case {case:?}: the published form must reject {rejects:?}, got {patterns:?}"
        );
    }
}

/// The access a connector's token is asked for is the CONNECTOR's own, so the caller reads it
/// whether or not the connector's row records an access: a client is never asked to invent the
/// scopes a connector's own driver needs.
#[tokio::test]
async fn the_access_a_token_is_asked_for_is_read_by_the_caller() {
    let router = emulator();

    // (case, the type, the access its row records)
    let rows = [
        (
            "a support platform whose row records the access its token is asked for",
            "ZENDESK",
            Some("read write"),
        ),
        (
            "a CRM whose row records the access of one module",
            "ZOHOCRM",
            Some("ZohoCRM.modules.READ"),
        ),
        (
            "a meetings platform whose row records no access at all",
            "ZOOM",
            None,
        ),
    ];
    for (case, connection_type, access) in rows {
        let read = describe(&router, connection_type).await;
        let scope = &read["AuthenticationConfiguration"]["OAuth2Properties"]["Scope"];
        assert_eq!(
            scope["PropertyType"].as_str(),
            Some("READ_ONLY"),
            "case {case:?}: the access is the connector's own, so the caller reads it, got {scope}"
        );
        assert_eq!(
            scope["DefaultValue"].as_str(),
            access,
            "case {case:?}: expected the access this row records, got {scope}"
        );
    }
}

/// The ENTITY a job names is an entity of THAT product, so the option is described naming the
/// product, and the catalog publishes a form for it only where the connector's own row records
/// one — the form being the set of names that one source publishes its entities under.
#[tokio::test]
async fn the_entity_option_names_the_product_and_carries_only_a_recorded_form() {
    let router = emulator();

    // (case, the type, the product its entities belong to, whether a form is published for the
    // option at all)
    let rows = [
        (
            "a support platform whose entities are picked from the ones the account holds",
            "ZENDESK",
            "Zendesk",
            false,
        ),
        (
            "a store platform whose entities are matched against a published form",
            "STRIPE",
            "Stripe",
            true,
        ),
        (
            "an analytics suite published under several words",
            "ADOBEANALYTICS",
            "Adobe Analytics",
            true,
        ),
    ];
    for (case, connection_type, product, publishes_a_form) in rows {
        let read = describe(&router, connection_type).await;
        let option = &read["ConnectionOptions"]["ENTITY_NAME"];
        assert_eq!(
            option["Description"].as_str(),
            Some(format!("Select your {product} entity.").as_str()),
            "case {case:?}: the option names the product whose entity the value is, got {option}"
        );
        let validations = option["Validations"].as_array().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: every option carries its validations, got {option}")
        });
        assert_eq!(
            !validations.is_empty(),
            publishes_a_form,
            "case {case:?}: a form is published for this option: {publishes_a_form}, got {option}"
        );
    }
}

/// The support platform the recordings behind these rows cite, read whole: the version of the
/// provider's API it reads entities through is published with what that version IS and with both
/// operations a job performs through it, and every create of such a connection names the secret
/// its credentials are held in.
#[tokio::test]
async fn a_connectors_api_version_and_stored_secret_are_published_as_its_row_records_them() {
    let router = emulator();

    let read = describe(&router, "ZENDESK").await;
    let api_version = &read["ConnectionOptions"]["API_VERSION"];
    assert_eq!(
        api_version["AllowedValues"][0]["Value"].as_str(),
        Some("v2"),
        "case ZENDESK: the one version this row records, got {api_version}"
    );
    assert_eq!(
        api_version["AllowedValues"][0]["Description"].as_str(),
        Some("Zendesk v2 API version."),
        "case ZENDESK: what that version IS, as this row records it, got {api_version}"
    );
    assert_eq!(
        string_list(api_version, "DataOperationScopes"),
        vec!["READ".to_string(), "WRITE".to_string()],
        "case ZENDESK: the operations a job performs through that version, got {api_version}"
    );

    let secret = &read["AuthenticationConfiguration"]["SecretArn"];
    assert_eq!(
        secret["Required"].as_bool(),
        Some(true),
        "case ZENDESK: every create of such a connection names the stored secret, got {secret}"
    );
}
