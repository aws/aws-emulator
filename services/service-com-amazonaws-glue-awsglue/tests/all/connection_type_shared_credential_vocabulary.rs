// SPDX-License-Identifier: CC0-1.0

//! The descriptors `DescribeConnectionType` publishes for EVERY connector reached the same way:
//! the vocabulary an admitted mechanism is named in, the connected app the caller registered
//! with the provider, the prompt its authorization server is asked for, the access its token is
//! asked for, and the form the entity of its source is named in.
//!
//! The rule under test: each of these is published from what the catalog records — the entry's
//! own authentication types, the provider the connector's row names, the access and the prompt
//! that row records — and never from a word composed for one kind of connector. So a mechanism
//! is named by the VALUE it is written as followed by what it is; the id of the connected app
//! the CALLER registered is required of every create that authorizes through that app, described
//! by naming the provider the app was built with; an authorization server that records no prompt
//! of its own is asked for the user's consent; the scopes are published under the member's own
//! name, supplied by the service where the row publishes the access and by the caller where it
//! records none; the entity option's form is described by naming the product whose entities the
//! value has to be one of; and an endpoint is read at the phase of the exchange that uses it
//! whether or not the catalog publishes an address for it.
//!
//! The rows differ along what the rule generalises over: which mechanism is admitted (an
//! account's own credentials, credentials the connector defines, the caller's own identity, a
//! provider's authorization server), how the type is published (catalogued under a vendor id, or
//! by the protocol its connector speaks), whether the connector's row records an account, a
//! prompt, an access or a provider of its own, and whether the source is reached by a driver of
//! this service's own or by calling the provider's API. Each table carries connectors the issue
//! these rules were recorded for does not cite.
//!
//! The members read (`AuthenticationConfiguration` and its `AuthenticationType`,
//! `OAuth2Properties` and `CustomAuthenticationProperties`, and `ConnectionOptions`) and the
//! per-property fields (`AllowedValues`, `DefaultValue`, `Description`, `DisplayName`,
//! `Required`, `Phase`, `PropertyType`, `Validations`) are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,AllowedValue,Validation")`).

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

/// The value admitted under `value` in the `AllowedValues` of `property`.
fn admitted<'a>(property: &'a Value, value: &str) -> &'a Value {
    property["AllowedValues"]
        .as_array()
        .and_then(|values| {
            values
                .iter()
                .find(|admitted| admitted["Value"].as_str() == Some(value))
        })
        .unwrap_or(&Value::Null)
}

/// Every mechanism a connection type admits is named by the VALUE it is written as — as the
/// label it is published under and as the opening of the account the catalog gives it — so one
/// mechanism reads the same way whichever connector admits it, and a mechanism the model adds
/// later reads the same way as the ones beside it.
///
/// The rows span the four modelled mechanisms over connectors published in both ways: credentials
/// a connector defines the keys of, an account's own user name and password, the caller's own
/// identity, and a provider's authorization server.
#[tokio::test]
async fn an_admitted_mechanism_is_named_by_the_value_it_is_written_as() {
    let router = emulator();

    // (case, the type read, the mechanism, what the catalog publishes it as)
    let rows = [
        (
            "credentials a monitoring vendor's connector defines",
            "DATADOG",
            "CUSTOM",
            "CUSTOM Authentication",
        ),
        (
            "an account's own credentials on a store reached by a driver",
            "MONGODB",
            "BASIC",
            "BASIC Authentication",
        ),
        (
            "the caller's own identity on a service of this cloud",
            "TIMESTREAM",
            "IAM",
            "IAM Authentication",
        ),
        (
            "a provider's own authorization server",
            "SALESFORCE",
            "OAUTH2",
            "OAUTH2 Authentication",
        ),
        (
            "a stream reached by a driver that takes any of three",
            "KAFKA",
            "BASIC",
            "BASIC Authentication",
        ),
        (
            "a connector published by the protocol it speaks",
            "BREVO",
            "CUSTOM",
            "CUSTOM Authentication",
        ),
    ];
    for (case, connection_type, mechanism, account) in rows {
        let read = describe(&router, connection_type).await;
        let property = &read["AuthenticationConfiguration"]["AuthenticationType"];
        let published = admitted(property, mechanism);
        assert_eq!(
            published.get("DisplayName").and_then(Value::as_str),
            Some(mechanism),
            "case {case:?}: expected {mechanism} published under the value as written, got \
             {property}"
        );
        assert_eq!(
            published.get("Description").and_then(Value::as_str),
            Some(account),
            "case {case:?}: expected {mechanism} published as {account:?}, got {property}"
        );
    }
}

/// A connector whose own row records its provider's account of a mechanism publishes THAT
/// account, over the one every connector admitting the mechanism carries.
#[tokio::test]
async fn a_row_recording_its_providers_account_of_a_mechanism_publishes_that_account() {
    let router = emulator();

    // (case, the type read, the mechanism, the account its own row records)
    let rows = [
        (
            "a platform whose accounts issue a personal access token",
            "ASANA",
            "CUSTOM",
            "PAT Authentication",
        ),
        (
            "a platform that ends its own account of the mechanism with a full stop",
            "DOMO",
            "OAUTH2",
            "OAUTH2 Authentication.",
        ),
    ];
    for (case, connection_type, mechanism, account) in rows {
        let read = describe(&router, connection_type).await;
        let property = &read["AuthenticationConfiguration"]["AuthenticationType"];
        assert_eq!(
            admitted(property, mechanism)
                .get("Description")
                .and_then(Value::as_str),
            Some(account),
            "case {case:?}: expected the account this row records, got {property}"
        );
    }
}

/// The id of the client application the CALLER registered with the provider is required of every
/// create that authorizes through that application — the service holds no application it did not
/// register — and both halves of it are described by naming the PROVIDER the application was
/// built with, which a row naming its provider apart from the product the listing publishes the
/// type under names as that row records it.
#[tokio::test]
async fn the_callers_own_connected_app_is_required_and_names_its_provider() {
    let router = emulator();

    // (case, the type read, the provider the app is registered with)
    let rows = [
        (
            "a connector whose provider is the product the listing names",
            "ADOBEANALYTICS",
            "Adobe Analytics",
        ),
        (
            "a connector whose published name is several words",
            "GOOGLEADS",
            "Google Ads",
        ),
        (
            "a connector whose row names the VENDOR apart from its product",
            "BLACKBAUD",
            "Blackbaud",
        ),
    ];
    for (case, connection_type, provider) in rows {
        let read = describe(&router, connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        let client_id = &oauth2["UserManagedClientApplicationClientId"];
        assert_eq!(
            client_id.get("Description").and_then(Value::as_str),
            Some(format!("Enter the clientId of your {provider} connected app.").as_str()),
            "case {case:?}: expected the client id described by naming {provider:?}, got \
             {client_id}"
        );
        assert_eq!(
            client_id.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: a create that authorizes through the caller's own app names its id, \
             got {client_id}"
        );
        assert!(
            client_id["ConditionallyRequired"][0]["UseAWSManagedClientApplication"]
                .as_str()
                .is_some(),
            "case {case:?}: expected the id published beside the case it is due in, got \
             {client_id}"
        );
        assert_eq!(
            oauth2["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"]
                .get("Description")
                .and_then(Value::as_str),
            Some(format!("Enter the ClientSecret of your {provider} connected app.").as_str()),
            "case {case:?}: expected the credential described by naming {provider:?}, got {}",
            oauth2["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"]
        );
    }
}

/// What a provider's authorization server is asked to show the user is the user's CONSENT unless
/// the connector's own row records another prompt, and the prompt is published by the service and
/// read by the caller in the exchange the user is sent through.
#[tokio::test]
async fn an_authorization_server_recording_no_prompt_is_asked_for_the_users_consent() {
    let router = emulator();

    // (case, the type read, the prompt published)
    let rows = [
        (
            "a connector whose row records no prompt of its own",
            "SALESFORCE",
            "consent",
        ),
        (
            "a second such connector, reached through another provider",
            "QUICKBOOKS",
            "consent",
        ),
        (
            "a connector whose row records that the user signs in and consents",
            "ADOBEANALYTICS",
            "login,consent",
        ),
        (
            "a connector whose row records that the user consents",
            "DOMO",
            "consent",
        ),
    ];
    for (case, connection_type, prompt) in rows {
        let read = describe(&router, connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"]["Prompt"];
        assert_eq!(
            descriptor.get("DefaultValue").and_then(Value::as_str),
            Some(prompt),
            "case {case:?}: expected the prompt {prompt:?}, got {descriptor}"
        );
        assert_eq!(
            descriptor.get("PropertyType").and_then(Value::as_str),
            Some("READ_ONLY"),
            "case {case:?}: the prompt is published by the connector and read by the caller, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor.get("Phase").and_then(Value::as_str),
            Some("AUTHENTICATION"),
            "case {case:?}: the prompt is read in the authorization exchange, got {descriptor}"
        );
    }
}

/// The scopes of the OAuth2 structure are published under the label the connector's own row
/// records for the member — the member's own name where it records none — with the access that
/// row publishes as the value a create stating none is served with. The access a connector's
/// token is asked for is the connector's own either way, so the caller reads it.
#[tokio::test]
async fn the_access_a_token_is_asked_for_is_published_under_the_members_own_name() {
    let router = emulator();

    // (case, the type read, the access its row publishes, the label it records)
    let rows = [
        (
            "a platform whose row publishes a single scope",
            "ASANA",
            Some("default"),
            "Scope",
        ),
        (
            "a lakehouse whose row publishes the access of its own API",
            "DATABRICKS",
            Some("all-apis"),
            "OAuth Scopes",
        ),
        (
            "a catalog server whose row publishes no access",
            "ICEBERGRESTCATALOG",
            None,
            "OAuth Scopes",
        ),
        (
            "a conferencing platform whose row publishes no access",
            "ZOOM",
            None,
            "Scope",
        ),
    ];
    for (case, connection_type, access, display_name) in rows {
        let read = describe(&router, connection_type).await;
        let scope = &read["AuthenticationConfiguration"]["OAuth2Properties"]["Scope"];
        assert_eq!(
            scope.get("DisplayName").and_then(Value::as_str),
            Some(display_name),
            "case {case:?}: the scopes are published under the label this row records, got \
             {scope}"
        );
        assert_eq!(
            scope.get("DefaultValue").and_then(Value::as_str),
            access,
            "case {case:?}: expected the access this row publishes, got {scope}"
        );
        assert_eq!(
            scope.get("PropertyType").and_then(Value::as_str),
            Some("READ_ONLY"),
            "case {case:?}: the access a connector's token is asked for is the connector's own, \
             so the caller reads it, got {scope}"
        );
        assert_eq!(
            string_list(scope, "PropertyTypes"),
            vec!["READ_ONLY".to_string()],
            "case {case:?}: the scopes state the one type they are supplied as, got {scope}"
        );
    }
}

/// The form the ENTITY option's value takes is described by naming the product whose entities the
/// value has to be one of, whether the connector's own row records the option or the shared
/// descriptor of every source reached over a vendor's API publishes it.
#[tokio::test]
async fn the_entity_options_form_names_the_product_whose_entity_it_is() {
    let router = emulator();

    // (case, the type read, the product its entities belong to)
    let rows = [
        (
            "a continuous-integration platform whose row records no entity option",
            "CIRCLECI",
            "CircleCI",
        ),
        (
            "a store platform whose row records the option for a read and a write",
            "WOOCOMMERCE",
            "WooCommerce",
        ),
        (
            "a payments platform whose row records the option",
            "STRIPE",
            "Stripe",
        ),
        (
            "a collaboration platform published under several words",
            "MICROSOFTTEAMS",
            "Microsoft Teams",
        ),
    ];
    for (case, connection_type, product) in rows {
        let read = describe(&router, connection_type).await;
        let option = &read["ConnectionOptions"]["ENTITY_NAME"];
        assert_eq!(
            option["Validations"][0]["Description"].as_str(),
            Some(format!("Entity name must be a valid {product} entity.").as_str()),
            "case {case:?}: expected the form described by naming {product:?}, got {option}"
        );
        assert_eq!(
            option["Validations"][0]["ValidationType"].as_str(),
            Some("REGEX"),
            "case {case:?}: the form is published as a pattern, got {option}"
        );
    }
}

/// An endpoint of the provider's authorization server is read at the phase of the EXCHANGE that
/// uses it, whoever writes the address: the server the user is sent to is read in the
/// authorization exchange whether the catalog publishes its address or the caller writes it, and
/// the token endpoint is carried from the connection's creation either way.
#[tokio::test]
async fn an_endpoint_is_read_at_the_phase_of_the_exchange_that_uses_it() {
    let router = emulator();

    // (case, the type read, whether the catalog publishes an authorization address for it)
    let rows = [
        (
            "a connector whose row publishes the address of its authorization server",
            "ADOBEANALYTICS",
            true,
        ),
        (
            "a lakehouse whose provider authorizes the client application",
            "DATABRICKS",
            false,
        ),
        (
            "a marketing platform whose provider authorizes the client application",
            "MARKETO",
            false,
        ),
    ];
    for (case, connection_type, published) in rows {
        let read = describe(&router, connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        let endpoint = &oauth2["AuthorizationCodeUrl"];
        assert_eq!(
            endpoint.get("DefaultValue").is_some(),
            published,
            "case {case:?}: an address is published for this endpoint: {published}, got {endpoint}"
        );
        assert_eq!(
            endpoint.get("Phase").and_then(Value::as_str),
            Some("AUTHENTICATION"),
            "case {case:?}: the server the user is sent to is read in the authorization \
             exchange, got {endpoint}"
        );
        assert_eq!(
            oauth2["TokenUrl"].get("Phase").and_then(Value::as_str),
            Some("CONNECTION_CREATION"),
            "case {case:?}: the token endpoint is carried from the connection's creation, got {}",
            oauth2["TokenUrl"]
        );
    }
}
