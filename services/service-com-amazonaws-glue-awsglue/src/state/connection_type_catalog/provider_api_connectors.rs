// SPDX-License-Identifier: CC0-1.0

//! What ONE application read over its PROVIDER'S OWN API publishes about itself, beside what
//! every connector reached that way publishes.
//!
//! These are the connectors the catalog publishes by the PROTOCOL they speak
//! ([`published_rest_connectors`](super::published_rest_connectors)) and whose own published
//! catalog the service records: the credential the provider issues and the key and template its
//! own requests carry it under, the headers the connector states for itself, the tenant, site or
//! account a request is addressed under, the base address of the provider's API, and — for a
//! connector authorized through the provider's own authorization server rather than with a key
//! it issued — the addresses of that server's endpoints and the access its token is asked for.
//!
//! A row here is read exactly as any other connector's row is
//! ([`CONNECTOR_PROFILES`](super::CONNECTOR_PROFILES)): the connector's own descriptors are
//! published over the shared descriptors of the way it reaches its source, so a connector whose
//! catalog records a credential key answers that key rather than the key every connector reached
//! with a provider-issued key is published with
//! ([`rest_connector_credential_descriptors`](super::rest_connector_credential_descriptors)).
//!
//! RECORDED catalog data, as every connector row is: none of it follows from the connection
//! type's name or from its family — the header a provider takes its credential in, the template
//! the value is written into, the segment of the address a tenant fills, the endpoints of the
//! provider's authorization server and the scopes its token is asked for are published per
//! connector, and two connectors read over their providers' APIs answer differently wherever
//! their own catalogs differ.

use super::*;

/// The header a request presents a credential in under the scheme a bearer token is sent by:
/// the key such a provider takes the value under, which is the one key the scheme names.
const AUTHORIZATION_HEADER: &str = "Authorization";

/// The template a credential sent as a BEARER token is written into: the scheme the value is
/// presented under, carrying the value in place of its placeholder, which is what a connector
/// sending a provider-issued token under that scheme publishes for its credential.
const BEARER_FORMAT: &str = "Bearer {value}";

/// The media type a connector states for the responses it asks its provider's API for, where
/// the catalog records that header as one the connector itself states.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The key a request states the media type it accepts under, as such a connector's catalog
/// records it.
const ACCEPT_HEADER: &str = "Accept";

/// A credential the PROVIDER issues, keyed as that provider's own API keys it: a value held on
/// the connection or in the secret it names, due of every create of such a connection, sent in a
/// request header, and published under the key the provider names it by rather than under a
/// label composed from that key.
const fn provider_credential(name: &'static str, description: &'static str) -> PropertySpec {
    PropertySpec::new(name, description)
        .required()
        .credential()
        .located_in(PROPERTY_LOCATION_HEADER)
        .labelled(name)
}

/// The template a credential sent under the BASIC scheme is written into; see
/// [`BEARER_FORMAT`].
const BASIC_FORMAT: &str = "Basic {value}";

/// The same credential where the provider takes it in the one header an AUTHORIZATION scheme
/// names, written into that scheme's own template: the scheme a provider presents its own key
/// under is published per connector, because the scheme is the provider's to name — a bearer
/// token, an account's own basic credentials, or a scheme the provider named after itself.
const fn authorization_credential(
    name: &'static str,
    description: &'static str,
    format: &'static str,
) -> PropertySpec {
    provider_credential(name, description)
        .sent_as(AUTHORIZATION_HEADER)
        .formatted_as(format)
}

/// The same credential where the provider takes it as a BEARER token: sent in the one header
/// that scheme names, written into that scheme's own template ([`BEARER_FORMAT`]). The scheme a
/// provider that publishes none of its own is reached under, so the credential every connector
/// of this kind is published with is composed from this one too
/// ([`published_rest_connectors`](super::published_rest_connectors)).
pub(super) const fn bearer_credential(
    name: &'static str,
    description: &'static str,
) -> PropertySpec {
    authorization_credential(name, description, BEARER_FORMAT)
}

/// The same credential where the provider takes it under the BASIC scheme
/// ([`BASIC_FORMAT`]).
const fn basic_credential(name: &'static str, description: &'static str) -> PropertySpec {
    authorization_credential(name, description, BASIC_FORMAT)
}

/// A credential the provider takes in a parameter of the request's QUERY rather than in a
/// header, under the key that provider names it by.
const fn query_credential(name: &'static str, description: &'static str) -> PropertySpec {
    provider_credential(name, description)
        .located_in(PROPERTY_LOCATION_QUERY_PARAM)
        .sent_as(name)
}

/// A header the CONNECTOR itself states on every request it makes — the version of the
/// provider's API it reads through, the media type it accepts: the service supplies the value
/// and the caller reads it, and the connector sends it on every request, so the catalog
/// publishes it as due and carrying the value the connector sends.
const fn published_header(
    name: &'static str,
    description: &'static str,
    default_value: &'static str,
) -> PropertySpec {
    published_parameter(name, description, default_value, PROPERTY_LOCATION_HEADER)
}

/// The same value where the connector writes it somewhere else in the request it makes — a
/// parameter of the query rather than a header; see [`published_header`].
const fn published_parameter(
    name: &'static str,
    description: &'static str,
    default_value: &'static str,
    location: &'static str,
) -> PropertySpec {
    PropertySpec::new(name, description)
        .required()
        .published()
        .located_in(location)
        .defaulting_to(default_value)
        .labelled(name)
}

/// The media-type header such a connector states for itself, as its catalog publishes the
/// descriptor.
const fn accepts_json(description: &'static str) -> PropertySpec {
    published_header(ACCEPT_HEADER, description, JSON_MEDIA_TYPE)
}

/// A tenant, site or account key the provider addresses its own API by, as the catalog
/// publishes the descriptor: a value the CALLER states, due of every create of such a
/// connection, travelling where the connector writes it in the request it makes, and published
/// under the provider's own key.
const fn addressed_by(
    name: &'static str,
    description: &'static str,
    location: &'static str,
) -> PropertySpec {
    PropertySpec::new(name, description)
        .required()
        .located_in(location)
        .labelled(name)
}

/// The `URL` descriptor of a connector whose catalog publishes a CHOICE of base addresses — one
/// per environment or per region of the provider's API: the caller picks which of them the
/// connection reaches, so the value is one a create states, the published addresses are the
/// ones it admits, and the first of them is the value it takes when a create states none.
pub(super) const fn base_address_among(addresses: &'static [PublishedValue]) -> PropertySpec {
    published_base_address(addresses[0].value)
        .admitting(addresses)
        .required()
}

/// The base addresses of the Square API, one per environment of the product.
const SQUARE_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://connect.squareup.com",
        "The production environment of the Square API.",
    ),
    described_value(
        "https://connect.squareupsandbox.com",
        "The customer's own test environment of the Square API.",
    ),
];

/// The base addresses of the Gusto API, one per environment of the product an account lives on.
const GUSTO_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://api.gusto.com",
        "The production environment of the Gusto API.",
    ),
    described_value(
        "https://api.gusto-demo.com",
        "The customer's own demo environment of the Gusto API.",
    ),
];

/// The release of that API this connector reads through, which is the version its requests
/// state; see [`GUSTO_ENDPOINTS`].
const GUSTO_API_VERSION: &str = "2024-04-01";

/// The base addresses of the Typeform API, one per region the provider serves an account's own
/// data in.
const TYPEFORM_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://api.typeform.com",
        "The Typeform API for an account served outside the European Union.",
    ),
    described_value(
        "https://api.eu.typeform.com",
        "The Typeform API for an account served in the European Union.",
    ),
];

/// The address the Zoho authorization server sends a user to for an authorization code, which
/// is the one such endpoint the provider runs for an account's own data centre.
const ZOHO_AUTHORIZATION_URL: &str = "https://accounts.zoho.com/oauth/v2/auth";

/// The address that same server issues tokens at; see [`ZOHO_AUTHORIZATION_URL`].
const ZOHO_TOKEN_URL: &str = "https://accounts.zoho.com/oauth/v2/token";

/// The authorization endpoint of that provider, as each of its products' connectors publishes
/// it: the catalog records the account of the endpoint per connector, so each product names
/// itself in it.
const fn zoho_authorization_urls(description: &'static str) -> [PublishedValue; 1] {
    [described_value(ZOHO_AUTHORIZATION_URL, description)]
}

/// The token endpoint of that provider, under the same rule; see [`zoho_authorization_urls`].
const fn zoho_token_urls(description: &'static str) -> [PublishedValue; 1] {
    [described_value(ZOHO_TOKEN_URL, description)]
}

/// The authorization endpoint of the Zoho Books connector.
const ZOHOBOOKS_AUTHORIZATION_URLS: &[PublishedValue] =
    &zoho_authorization_urls("ZohoBooks auth code URL.");
/// Its token endpoint; see [`ZOHOBOOKS_AUTHORIZATION_URLS`].
const ZOHOBOOKS_TOKEN_URLS: &[PublishedValue] = &zoho_token_urls("ZohoBooks token URL.");
/// The authorization endpoint of the Zoho Desk connector.
const ZOHODESK_AUTHORIZATION_URLS: &[PublishedValue] =
    &zoho_authorization_urls("ZohoDesk auth code URL.");
/// Its token endpoint; see [`ZOHODESK_AUTHORIZATION_URLS`].
const ZOHODESK_TOKEN_URLS: &[PublishedValue] = &zoho_token_urls("ZohoDesk token URL.");
/// The authorization endpoint of the Zoho Invoice connector.
const ZOHOINVOICE_AUTHORIZATION_URLS: &[PublishedValue] =
    &zoho_authorization_urls("ZohoInvoice auth code URL.");
/// Its token endpoint; see [`ZOHOINVOICE_AUTHORIZATION_URLS`].
const ZOHOINVOICE_TOKEN_URLS: &[PublishedValue] = &zoho_token_urls("ZohoInvoice token URL.");

/// The address of the Xero authorization server a user is sent to for an authorization code.
const XERO_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    "https://login.xero.com/identity/connect/authorize",
    "Xero auth code URL.",
)];

/// The address that provider issues tokens at; see [`XERO_AUTHORIZATION_URLS`].
const XERO_TOKEN_URLS: &[PublishedValue] = &[described_value(
    "https://identity.xero.com/connect/token",
    "Xero token URL.",
)];

/// The descriptor such a connector publishes for the endpoint the USER is sent to: the caller
/// writes the address — the provider runs one per data centre or region of the account — so the
/// value is matched against the form an address is written in, and it is read in the
/// authorization exchange itself. What the descriptor states nothing of stays as the shared one
/// publishes it, the published address among it
/// ([`ConnectorProfile::published_oauth2_properties`](super::ConnectorProfile::published_oauth2_properties)).
const AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER: &[PropertySpec] =
    &[
        PropertySpec::new("AuthorizationCodeUrl", AUTHORIZATION_CODE_URL_DESCRIPTION)
            .supplied_at_authentication()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
    ];

/// The addresses of the Gusto authorization server, one per environment of the product an
/// account lives on, each under the label of that environment: an account built against the
/// provider's demo environment is authorized there and a live one on the production host, so the
/// caller states which of the two its own account is on.
const GUSTO_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://api.gusto.com/oauth/authorize",
        "Gusto Production auth code URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://api.gusto-demo.com/oauth/authorize",
        "Gusto Demo auth code URL.",
    )
    .named(DEMO_ENVIRONMENT),
];

/// The addresses that same server issues tokens at; see [`GUSTO_AUTHORIZATION_URLS`].
const GUSTO_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://api.gusto.com/oauth/token",
        "Gusto Production token URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://api.gusto-demo.com/oauth/token",
        "Gusto Demo token URL.",
    )
    .named(DEMO_ENVIRONMENT),
];

/// The environment of the product a customer builds against before it is live, as that
/// provider's catalog names it; see [`PRODUCTION_ENVIRONMENT`](super::PRODUCTION_ENVIRONMENT).
const DEMO_ENVIRONMENT: &str = "Demo";

/// The base addresses of the Amplitude Experiment management API, one per region the provider
/// serves an account's own data in.
const AMPLITUDE_EXPERIMENT_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://experiment.amplitude.com",
        "The Amplitude Experiment API for an account served outside the European Union.",
    ),
    described_value(
        "https://experiment.eu.amplitude.com",
        "The Amplitude Experiment API for an account served in the European Union.",
    ),
];

/// The base addresses of the Avalara AvaTax API, one per environment of the product an account
/// is created against.
///
/// RECORDED: this connector's row publishes each address under NO label of its own, so each is
/// published under the address as written — the label of an admitted value is recorded per
/// connector, like everything else of its row, and a row recording none names the value itself.
const AVALARA_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://rest.avatax.com",
        "The production environment of the Avalara AvaTax API.",
    ),
    described_value(
        "https://sandbox-rest.avatax.com",
        "The customer's own test environment of the Avalara AvaTax API.",
    ),
];

/// The base addresses of the Honeycomb API, one per region the provider serves an account's own
/// data in.
const HONEYCOMB_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://api.honeycomb.io",
        "The Honeycomb API for an account served outside the European Union.",
    ),
    described_value(
        "https://api.eu1.honeycomb.io",
        "The Honeycomb API for an account served in the European Union.",
    ),
];

/// The release of the GoCardless API this connector reads through, which is the version its
/// requests state under that provider's own header.
const GOCARDLESS_API_VERSION: &str = "2015-07-06";

/// The release of the Finch API this connector reads through, which is the version its requests
/// state under that provider's own header.
const FINCH_API_VERSION: &str = "2020-09-17";

/// The release of the folk API this connector reads through, under the same rule; see
/// [`FINCH_API_VERSION`].
const FOLK_API_VERSION: &str = "2025-06-09";

/// The scheme the GetResponse API presents a provider-issued key under: the scheme that provider
/// named after the key it issues, which carries the key in place of the template's placeholder.
const GETRESPONSE_API_KEY_FORMAT: &str = "api-key {value}";

/// The release of the Klaviyo API this connector reads through, which that provider names a
/// REVISION and takes under a header of that name.
const KLAVIYO_API_REVISION: &str = "2024-10-15";

/// The scheme the Klaviyo API presents a provider-issued key under: the scheme that provider
/// named after itself, which carries the key in place of the template's placeholder.
const KLAVIYO_API_KEY_FORMAT: &str = "Klaviyo-API-Key {value}";

/// The scheme the Omnisend API presents a provider-issued key under, under the same rule; see
/// [`KLAVIYO_API_KEY_FORMAT`].
const OMNISEND_API_KEY_FORMAT: &str = "Omnisend-API-Key {value}";

/// The scheme the Statuspage API presents a provider-issued key under: the scheme that provider
/// names its own authorizations by, which carries the key in place of the template's
/// placeholder.
const STATUSPAGE_API_KEY_FORMAT: &str = "OAuth {value}";

/// The header the Octopus Deploy API takes a provider-issued key in: the key that provider named
/// after itself, which is the one header its own requests present the value in.
const OCTOPUS_API_KEY_HEADER: &str = "X-Octopus-ApiKey";

/// The header the Pinecone API takes a provider-issued key in, under the same rule; see
/// [`OCTOPUS_API_KEY_HEADER`].
const PINECONE_API_KEY_HEADER: &str = "Api-Key";

/// The header the Postman API takes a provider-issued key in, under the same rule; see
/// [`OCTOPUS_API_KEY_HEADER`].
const POSTMAN_API_KEY_HEADER: &str = "X-Api-Key";

/// The release of the Persona API this connector reads through, which is the version its
/// requests state under that provider's own header.
const PERSONA_API_VERSION: &str = "2023-01-05";

/// The spellings the Persona API writes the keys of its documents in, as that provider names
/// them: a key inflected to each of the three forms its own catalog publishes.
const PERSONA_KEY_INFLECTIONS: &[PublishedValue] =
    &[value("camel"), value("kebab"), value("snake")];

/// The spelling of those three the provider writes when a request states none, which is the one
/// this connector reads through unless a create states another.
const PERSONA_KEY_INFLECTION: &str = "kebab";

/// The media type the Rootly API reads and answers its documents in, which that provider names
/// after the document format its own API speaks.
const ROOTLY_MEDIA_TYPE: &str = "application/vnd.api+json";

/// The base addresses of the Sentry API: the address that provider serves an organization's own
/// data at, and the one it serves an account whose data lives in the European Union at.
const SENTRY_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://sentry.io",
        "The Sentry API for an account served outside the European Union.",
    ),
    described_value(
        "https://de.sentry.io",
        "The Sentry API for an account served in the European Union.",
    ),
];

/// The base addresses of the FireHydrant API, one per region the provider serves an account's
/// own data in — each the address of the release this connector reads through, as that provider
/// publishes it.
const FIREHYDRANT_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://api.firehydrant.io/v1",
        "The FireHydrant API for an account served outside the European Union.",
    ),
    described_value(
        "https://api.eu.firehydrant.io/v1",
        "The FireHydrant API for an account served in the European Union.",
    ),
];

/// The base addresses of the Rho API, one per environment of the product a connection may be
/// created against.
const RHO_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://api.rho.co",
        "The production environment of the Rho API.",
    ),
    described_value(
        "https://api.sandbox.rho.co",
        "The customer's own test environment of the Rho API.",
    ),
];

/// The scheme the PagerDuty API presents a provider-issued key under: the scheme that provider
/// named after the token it issues, which names the value as the parameter its own scheme takes.
const PAGERDUTY_TOKEN_FORMAT: &str = "Token token={value}";

/// The scheme the LogRocket API presents a provider-issued key under: the scheme that provider
/// named after the token it issues, which carries the key in place of the template's
/// placeholder.
const LOGROCKET_TOKEN_FORMAT: &str = "token {value}";

/// The base addresses of the Amplitude API, one per region the provider serves an account's own
/// data in.
const AMPLITUDE_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://amplitude.com",
        "The Amplitude API for an account served outside the European Union.",
    ),
    described_value(
        "https://analytics.eu.amplitude.com",
        "The Amplitude API for an account served in the European Union.",
    ),
];

/// The base addresses of the Coalesce app, one per region the provider serves an account's own
/// data in.
const COALESCE_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://app.coalescesoftware.io",
        "The Coalesce app for an account served in the United States.",
    ),
    described_value(
        "https://app.eu.coalescesoftware.io",
        "The Coalesce app for an account served in the European Union.",
    ),
];

/// The address the Bitbucket authorization server sends a user to for an authorization code.
const BITBUCKET_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    "https://bitbucket.org/site/oauth2/authorize",
    "Bitbucket auth code URL.",
)];

/// The address that same server issues tokens at; see [`BITBUCKET_AUTHORIZATION_URLS`].
const BITBUCKET_TOKEN_URLS: &[PublishedValue] = &[described_value(
    "https://bitbucket.org/site/oauth2/access_token",
    "Bitbucket token URL.",
)];

/// The address the Contentful authorization server sends a user to for an authorization code.
const CONTENTFUL_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    "https://be.contentful.com/oauth/authorize",
    "Contentful auth code URL.",
)];

/// The address that same server issues tokens at; see [`CONTENTFUL_AUTHORIZATION_URLS`].
const CONTENTFUL_TOKEN_URLS: &[PublishedValue] = &[described_value(
    "https://be.contentful.com/oauth/token",
    "Contentful token URL.",
)];

/// The environment of a Contentful space this connector reads when a create states none: the
/// one every space is published with, which is what makes the environment a property a create
/// may leave unset.
const CONTENTFUL_ENVIRONMENT: &str = "master";

/// The scheme the dbt Cloud API presents a provider-issued key under: the scheme that provider
/// named after the token it issues, which carries the key in place of the template's
/// placeholder.
const DBT_TOKEN_FORMAT: &str = "Token {value}";

/// The base addresses of the Brex platform API, one per environment of the product a connection
/// may be created against.
const BREX_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://platform.brexapis.com",
        "The production environment of the Brex platform API.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://platform.staging.brexapis.com",
        "The customer's own staging environment of the Brex platform API.",
    )
    .named(STAGING_ENVIRONMENT),
];

/// The base addresses of the ShipBob API, one per environment of the product, under the same
/// rule; see [`BREX_ENDPOINTS`].
const SHIPBOB_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://api.shipbob.com",
        "The production environment of the ShipBob API.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://sandbox-api.shipbob.com",
        "The customer's own test environment of the ShipBob API.",
    )
    .named(SANDBOX_ENVIRONMENT),
];

/// The media type the Recurly API answers a request in: the type that provider versions its own
/// API by, so the version this connector reads through is the media type it accepts rather than a
/// header of its own.
const RECURLY_MEDIA_TYPE: &str = "application/vnd.recurly.v2021-02-25";

/// One row per connector read over its provider's own API whose published catalog the service
/// records; see this module's own documentation for what a row holds.
pub(super) const PROVIDER_API_CONNECTORS: &[ConnectorProfile] = &[
    // The connectors reached with a key or a token the vendor issues rather than through an
    // authorization server, whose rows the catalog records the credential key of: each publishes
    // the BASE ADDRESS of the vendor's own API as the value its `URL` property takes when a
    // create states none ([`published_base_address`]) and the KEYS its credential map is keyed
    // by — the keys `AuthenticationConfigurationInput$CustomAuthenticationCredentials` is
    // addressed with, "the connector itself defines" them, so a create of such a connection
    // states its credential under the key published here and under no other, in the place and
    // under the key that provider takes it in.
    profile("ADYEN")
        .properties(&[published_base_address("https://management-live.adyen.com")])
        .credentials(&[provider_credential("api_key", "Your Adyen API key.")
            .sent_as("X-API-Key")]),
    profile("AIRSHIP")
        .properties(&[published_base_address("https://go.airship.com")])
        .credentials(&[bearer_credential(
            "access_token",
            "Your Airship bearer token.",
        )]),
    // Reached with the account's own key pair, which that product's API takes as a user name
    // and a password — so its credentials are the modelled basic ones rather than a credential
    // map of the connector's own, and the catalog publishes no credential key for it. Its API is
    // served at the address of the region the account's own data is served in, which is the
    // choice a create of such a connection picks from.
    profile("AMPLITUDE").properties(&[base_address_among(AMPLITUDE_ENDPOINTS)]),
    profile("ANTHROPIC")
        .properties(&[published_base_address("https://api.anthropic.com")])
        .credentials(&[provider_credential("apiKey", "Your Anthropic API key.")
            .sent_as("x-api-key")]),
    profile("APOLLO")
        .properties(&[published_base_address("https://api.apollo.io")])
        .credentials(&[provider_credential("apiKey", "Your Apollo API key.")
            .sent_as("x-api-key")]),
    // The experimentation platform, read through the MANAGEMENT key its provider issues and
    // presented as a bearer token, at the address of the region the account's data is served
    // in.
    profile("AMPLITUDE-EXPERIMENT")
        .properties(&[base_address_among(AMPLITUDE_EXPERIMENT_ENDPOINTS)])
        .credentials(&[bearer_credential(
            "management_api_key",
            "The management API key Amplitude Experiment issues for your account.",
        )]),
    // The CRM read with the key its provider issues, presented as a bearer token: the connector
    // states the media type it accepts on every request it makes.
    profile("ATTIO")
        .properties(&[accepts_json(
            "The media type the Attio API answers this connector in.",
        )])
        .credentials(&[bearer_credential(
            "api_key",
            "The API key Attio issues for your workspace.",
        )]),
    // The tax platform, read with the key its provider issues under the BASIC scheme, in the
    // environment of the product the account was created against.
    profile("AVALARA")
        .properties(&[base_address_among(AVALARA_ENDPOINTS)])
        .credentials(&[basic_credential(
            "api_key",
            "The API key Avalara AvaTax issues for your account.",
        )]),
    // The source-code platform, reached EITHER through the provider's own authorization server
    // or with the key that provider issues presented under the BASIC scheme, whichever the
    // caller holds.
    profile("BITBUCKET")
        .credentials(&[basic_credential(
            "api_key",
            "The API key Bitbucket issues for your workspace.",
        )])
        .authorization_urls(BITBUCKET_AUTHORIZATION_URLS)
        .token_urls(BITBUCKET_TOKEN_URLS),
    // The financial platform, read with the token its provider issues presented as a bearer
    // token, in the environment of the product the account was created against.
    profile("BREX")
        .properties(&[base_address_among(BREX_ENDPOINTS)])
        .credentials(&[bearer_credential(
            "api_token",
            "The API token Brex issues for your account.",
        )]),
    // The scheduling platform served at the one address its provider runs its API on, read with
    // the personal access token that provider issues: a request addresses the ORGANIZATION whose
    // events it reads in the query the connector writes.
    profile("CALENDLY")
        .properties(&[
            addressed_by(
                "organization",
                "Enter the URI of the Calendly organization this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            )
            .sent_as("organization"),
            published_base_address("https://api.calendly.com")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "personalAccessToken",
            "The personal access token Calendly issues for your account.",
        )]),
    // The payments platform served on the account's OWN subdomain: the subdomain is the one
    // thing a create has to name, and the address the connector reaches is written over it.
    profile("CHECKOUT")
        .properties(&[
            addressed_by(
                "SUBDOMAIN",
                "Enter the subdomain of the Checkout.com account this connection reads.",
                PROPERTY_LOCATION_PATH,
            ),
            // Recorded: the catalog publishes the address this connector reaches, written over
            // the subdomain a create names, as a value the SERVICE supplies and the caller reads.
            published_base_address("https://{SUBDOMAIN}.api.checkout.com")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "apiKey",
            "The API key Checkout.com issues for your account.",
        )]),
    // The work-management platform served at the one address its provider runs its API on: that
    // provider takes the token it issues in the one header an authorization scheme names, written
    // into no template at all — the value is sent as the provider issued it.
    profile("CLICKUP")
        .properties(&[published_base_address("https://api.clickup.com/api/v2")
            .published()
            .required()])
        .credentials(&[provider_credential(
            "api_token",
            "The API token ClickUp issues for your workspace.",
        )
        .sent_as(AUTHORIZATION_HEADER)]),
    // The data-transformation platform, read with the access token its provider issues presented
    // as a bearer token, at the address of the region the account's data is served in.
    profile("COALESCE")
        .properties(&[base_address_among(COALESCE_ENDPOINTS)])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token Coalesce issues for your account.",
        )]),
    // The document platform served at the one address its provider runs its API on, read with
    // the key that provider issues presented as a bearer token.
    profile("CODA")
        .properties(&[published_base_address("https://coda.io/apis/v1")
            .published()
            .required()])
        .credentials(&[bearer_credential(
            "api_key",
            "The API key Coda issues for your account.",
        )]),
    // The content platform, reached EITHER through the provider's own authorization server or
    // with the access token that provider issues: a request addresses the SPACE whose content it
    // reads and the environment of that space through segments of the address.
    profile("CONTENTFUL")
        .properties(&[
            addressed_by(
                "spaceId",
                "Enter the id of the Contentful space this connection reads.",
                PROPERTY_LOCATION_PATH,
            ),
            addressed_by(
                "environment",
                "Enter the environment of that Contentful space this connection reads.",
                PROPERTY_LOCATION_PATH,
            )
            .defaulting_to(CONTENTFUL_ENVIRONMENT),
        ])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token Contentful issues for your space.",
        )])
        .authorization_urls(CONTENTFUL_AUTHORIZATION_URLS)
        .token_urls(CONTENTFUL_TOKEN_URLS),
    // The CRM whose API takes the key it issues and the ADDRESS of the user it was issued for,
    // each under a header of the provider's own naming, and states the application the key reads
    // through on every request the connector makes.
    profile("COPPER")
        .properties(&[
            // Recorded: the catalog publishes this header as one a create may leave unstated —
            // the connector sends the application it reads through whether or not a create names
            // it — so the requirement is the one this row records and not the one every header a
            // connector states for itself carries.
            published_header(
                "application",
                "The Copper application this connector reads the account's records through.",
                "developer_api",
            )
            .optional()
            .sent_as("X-PW-Application"),
            published_base_address("https://api.copper.com/developer_api/v1")
                .published()
                .required(),
        ])
        .credentials(&[
            provider_credential(
                "apiKey",
                "The API key Copper issues for your account.",
            )
            .sent_as("X-PW-AccessToken"),
            provider_credential(
                "email",
                "The address of the Copper user that key was issued for.",
            )
            .sent_as("X-PW-UserEmail"),
        ]),
    // The analytics platform, read with the key its provider issues presented under the scheme
    // that provider named after the token it issues.
    profile("DBT").credentials(&[authorization_credential(
        "api_key",
        "The API token dbt Cloud issues for your account.",
        DBT_TOKEN_FORMAT,
    )]),
    // The employment-data platform served at the one address its provider runs its API on, read
    // with the access token that provider issues presented as a bearer token: every request
    // states the release of that API the connector reads through, under the provider's own
    // header for it.
    profile("FINCH")
        .properties(&[
            published_header(
                "Finch-API-Version",
                "The version of the Finch API this connector reads through.",
                FINCH_API_VERSION,
            ),
            published_base_address("https://api.tryfinch.com")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token Finch issues for your account.",
        )]),
    // The incident-management platform, read with the key its provider issues presented as a
    // bearer token, at the address of the region the account's own data is served in — each the
    // address of the release of that API the connector reads through.
    profile("FIREHYDRANT")
        .properties(&[base_address_among(FIREHYDRANT_ENDPOINTS)])
        .credentials(&[bearer_credential(
            "apiKey",
            "The API key FireHydrant issues for your organization.",
        )]),
    // The CRM served at the one address its provider runs its API on, read with the key that
    // provider issues presented as a bearer token: every request states the release of that API
    // the connector reads through, under the provider's own header for it.
    profile("FOLK")
        .properties(&[
            published_header(
                "api_version",
                "The version of the Folk API this connector reads through.",
                FOLK_API_VERSION,
            )
            .sent_as("X-API-Version"),
            published_base_address("https://api.folk.app")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "api_key",
            "The API key Folk issues for your workspace.",
        )]),
    // The customer-communication platform served at the one address its provider runs its API on,
    // read with the token that provider issues presented as a bearer token.
    profile("FRONT")
        .properties(&[published_base_address("https://api2.frontapp.com")
            .published()
            .required()])
        .credentials(&[bearer_credential(
            "api_token",
            "The API token Front issues for your workspace.",
        )]),
    // The digital-experience platform, read with the key its provider issues presented under the
    // BASIC scheme, at the one address it serves that API on.
    profile("FULLSTORY")
        .properties(&[published_base_address("https://api.fullstory.com")
            .published()
            .required()])
        .credentials(&[basic_credential(
            "apiKey",
            "The API key Fullstory issues for your organization.",
        )]),
    // The email-marketing platform served at the one address its provider runs the release this
    // connector reads through on: that provider takes the key it issues under a header of its own
    // naming, written into the scheme it named after that key, and the connector states the media
    // type it accepts on every request it makes.
    profile("GETRESPONSE")
        .properties(&[
            accepts_json("The media type the GetResponse API answers this connector in."),
            published_base_address("https://api.getresponse.com/v3")
                .published()
                .required(),
        ])
        .credentials(&[provider_credential(
            "api_key",
            "The API key GetResponse issues for your account.",
        )
        .sent_as("X-Auth-Token")
        .formatted_as(GETRESPONSE_API_KEY_FORMAT)]),
    // The publishing platform, whose content API takes the key it issues as a parameter of the
    // QUERY rather than in a header, and whose requests state how many records of a collection
    // the connector reads at a time.
    profile("GHOST")
        .properties(&[published_parameter(
            "limit",
            "How many records of a Ghost collection this connector reads at a time.",
            "all",
            PROPERTY_LOCATION_QUERY_PARAM,
        )
        // Recorded: the provider takes the page size under the key the descriptor is named by,
        // and the connector reads through the size it publishes when a create states none, so
        // the value is one a create may leave unstated.
        .sent_as("limit")
        .optional()])
        .credentials(&[query_credential(
            "key",
            "The content API key Ghost issues for your site.",
        )]),
    // The payments platform: its API is read with the access token it issues, presented as a
    // bearer token, and every request states the version of that API the connector reads
    // through, at the one address the provider serves it on.
    profile("GOCARDLESS")
        .properties(&[
            published_header(
                "GoCardless-Version",
                "The version of the GoCardless API this connector reads through.",
                GOCARDLESS_API_VERSION,
            ),
            published_base_address("https://api.gocardless.com")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token GoCardless issues for your account.",
        )]),
    // The observability platform, read with the key its provider issues presented as a bearer
    // token: the catalog records no address of its own for it, because each account's stack is
    // served on a host of that account's own.
    profile("GRAFANA").credentials(&[bearer_credential(
        "api_key",
        "The access policy token Grafana Cloud issues for your stack.",
    )]),
    // The software-delivery platform: its API takes the key it issues under a header of its own
    // naming, and a request addresses the ACCOUNT whose pipelines it reads in the query the
    // connector writes.
    profile("HARNESS")
        .properties(&[
            addressed_by(
                "accountIdentifier",
                "Enter the identifier of the Harness account this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            published_base_address("https://app.harness.io"),
        ])
        .credentials(&[provider_credential(
            "apiKey",
            "The API key Harness issues for your account.",
        )
        .sent_as("x-api-key")]),
    // The analytics workspace served on the account's OWN host: the subdomain that host is
    // published under is the one thing a create has to name, and the address the connector
    // reaches is written over it.
    profile("HEX")
        .properties(&[
            addressed_by(
                "SUBDOMAIN",
                "Enter the subdomain of the Hex workspace this connection reads.",
                PROPERTY_LOCATION_PATH,
            )
            .supplied_at_connection_creation()
            // Recorded: the subdomain the provider serves a workspace of the product's own
            // tenant on, which is the value a create that states none is served with.
            .defaulting_to("app"),
            published_base_address("https://{SUBDOMAIN}.hex.tech")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token Hex issues for your workspace.",
        )]),
    // The observability platform, read with the key its provider issues presented as a bearer
    // token, at the address of the region the account's data is served in: a request addresses
    // the TEAM whose datasets it reads through a segment of the address.
    profile("HONEYCOMB")
        .properties(&[
            addressed_by(
                "team",
                "Enter the slug of the Honeycomb team this connection reads.",
                PROPERTY_LOCATION_PATH,
            ),
            base_address_among(HONEYCOMB_ENDPOINTS),
        ])
        .credentials(&[bearer_credential(
            "apiKey",
            "The API key Honeycomb issues for your team.",
        )]),
    // The CRM served on the POD the account's data lives on: the key its provider issues is
    // taken under the BASIC scheme, and the address the connector reaches is written over that
    // pod.
    profile("INSIGHTLY")
        .properties(&[
            addressed_by(
                "POD",
                "Enter the pod the Insightly account this connection reads lives on.",
                PROPERTY_LOCATION_PATH,
            )
            .supplied_at_connection_creation()
            // Recorded: the pod the provider serves an account on when its catalog names no
            // other, which is the value a create that states none is served with.
            .defaulting_to("na1"),
            published_base_address("https://api.{POD}.insightly.com")
                .published()
                .required(),
        ])
        .credentials(&[basic_credential(
            "api_key",
            "The API key Insightly issues for your account.",
        )]),
    // The marketing platform, read with the key its provider issues under a scheme that
    // provider named after itself, and whose requests state the REVISION of the API the
    // connector reads through.
    profile("KLAVIYO")
        .properties(&[
            published_header(
                "revision",
                "The revision of the Klaviyo API this connector reads through.",
                KLAVIYO_API_REVISION,
            ),
            published_base_address("https://a.klaviyo.com"),
        ])
        .credentials(&[authorization_credential(
            "api_key",
            "The API key Klaviyo issues for your account.",
            KLAVIYO_API_KEY_FORMAT,
        )]),
    // The observability platform: its API takes the key it issues under a header of the
    // provider's own naming, at the one address it serves that API on.
    profile("NEWRELIC")
        .properties(&[published_base_address("https://api.newrelic.com")
            .published()
            .required()])
        .credentials(&[provider_credential(
            "apiKey",
            "The user API key New Relic issues for your account.",
        )
        .sent_as("Api-Key")]),
    // The knowledge platform: its API takes the key it issues in the one header an authorization
    // scheme names, written into no template at all — the value is sent as the provider issued
    // it — at the one address it serves the release this connector reads through on.
    profile("NUCLINO")
        .properties(&[published_base_address("https://api.nuclino.com/v0")
            .published()
            .required()])
        .credentials(&[provider_credential(
            "apiKey",
            "The API key Nuclino issues for your team.",
        )
        .sent_as(AUTHORIZATION_HEADER)]),
    // The deployment platform, served on the space an account runs its own instance of: that
    // provider takes the key it issues under a header it named after itself, written into no
    // template at all — the value is sent as the provider issued it.
    profile("OCTOPUS").credentials(&[provider_credential(
        "apiKey",
        "The API key Octopus Deploy issues for your space.",
    )
    .sent_as(OCTOPUS_API_KEY_HEADER)]),
    // The email-marketing platform served at the one address its provider runs the release this
    // connector reads through on, read with the key that provider issues presented under the
    // scheme it named after itself.
    profile("OMNISEND")
        .properties(&[published_base_address("https://api.omnisend.com/v3")
            .published()
            .required()])
        .credentials(&[authorization_credential(
            "api_key",
            "The API key Omnisend issues for your account.",
            OMNISEND_API_KEY_FORMAT,
        )]),
    // The vector database, read at the one address its provider serves its control plane on:
    // that provider takes the key it issues under a header of its own naming, carrying the value
    // in the template the bearer scheme names.
    profile("PINECONE")
        .properties(&[published_base_address("https://api.pinecone.io")
            .published()
            .required()])
        .credentials(&[provider_credential(
            "api_key",
            "The API key Pinecone issues for your project.",
        )
        .sent_as(PINECONE_API_KEY_HEADER)
        .formatted_as(BEARER_FORMAT)]),
    // The API platform, read with the key its provider issues under a header of that provider's
    // own naming, carrying the value in the same template; see the row above.
    profile("POSTMAN").credentials(&[provider_credential(
        "api_key",
        "The API key Postman issues for your account.",
    )
    .sent_as(POSTMAN_API_KEY_HEADER)
    .formatted_as(BEARER_FORMAT)]),
    // The status-page platform, read with the key its provider issues presented under the scheme
    // that provider names its own authorizations by.
    profile("STATUSPAGE").credentials(&[authorization_credential(
        "api_key",
        "The API key Statuspage issues for your organization.",
        STATUSPAGE_API_KEY_FORMAT,
    )]),
    // The session-replay platform: its API is read with the key its provider issues, presented
    // under the scheme that provider named after the token, and a request addresses the
    // ORGANIZATION and the PROJECT whose sessions it reads through segments of the address, which
    // the published base address is written over.
    profile("LOGROCKET")
        .properties(&[
            addressed_by(
                "ORGANIZATION_ID",
                "Enter the identifier of the LogRocket organization this connection reads.",
                PROPERTY_LOCATION_PATH,
            ),
            addressed_by(
                "PROJECT_ID",
                "Enter the identifier of the LogRocket project this connection reads.",
                PROPERTY_LOCATION_PATH,
            ),
            published_base_address(
                "https://api.logrocket.com/v1/orgs/{ORGANIZATION_ID}/apps/{PROJECT_ID}",
            )
            .published()
            .required(),
        ])
        .credentials(&[authorization_credential(
            "apiKey",
            "The API key LogRocket issues for your organization.",
            LOGROCKET_TOKEN_FORMAT,
        )]),
    // The payments platform, read with the key its provider issues presented as a bearer token, at
    // the one address it serves the release this connector reads through on.
    profile("MOLLIE")
        .properties(&[published_base_address("https://api.mollie.com/v2")
            .published()
            .required()])
        .credentials(&[bearer_credential(
            "apiKey",
            "The API key Mollie issues for your organization.",
        )]),
    // The conversational-AI platform served at the one address its provider runs its app on, read
    // with the key that provider issues presented as a bearer token.
    profile("LIVECHATAI")
        .properties(&[published_base_address("https://app.livechatai.com")
            .published()
            .required()])
        .credentials(&[bearer_credential(
            "api_key",
            "The API key LiveChatAI issues for your account.",
        )]),
    // The marketing platform: its API takes the APPLICATION the key was issued for and the key
    // itself, each under a header the provider names after itself, and is served at the one
    // address the provider runs the release this connector reads through on.
    profile("ONTRAPORT")
        .properties(&[published_base_address("https://api.ontraport.com/1")
            .published()
            .required()])
        .credentials(&[
            provider_credential(
                "Api-Appid",
                "The id Ontraport issues for the application this connection reads through.",
            ),
            provider_credential(
                "Api-Key",
                "The API key Ontraport issues for that application.",
            ),
        ]),
    // The incident-response platform, read with the key its provider issues presented under the
    // scheme that provider named after the token it issues, at the one address it serves that API
    // on.
    profile("PAGERDUTY")
        .properties(&[published_base_address("https://api.pagerduty.com")
            .published()
            .required()])
        .credentials(&[authorization_credential(
            "apiKey",
            "The API key PagerDuty issues for your account.",
            PAGERDUTY_TOKEN_FORMAT,
        )]),
    // The identity platform, read with the key its provider issues presented as a bearer token:
    // every request states the release of that API the connector reads through and the spelling
    // the provider writes the keys of its documents in.
    profile("PERSONA")
        .properties(&[
            published_header(
                "Key-Inflection",
                "The spelling the Persona API writes the keys of its documents in.",
                PERSONA_KEY_INFLECTION,
            )
            .admitting(PERSONA_KEY_INFLECTIONS),
            published_header(
                "Persona-Version",
                "The version of the Persona API this connector reads through.",
                PERSONA_API_VERSION,
            ),
            published_base_address("https://api.withpersona.com")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "api_key",
            "The API key Persona issues for your organization.",
        )]),
    // The banking platform, read with the access token its provider issues presented as a bearer
    // token, in the environment of the product the account was created against.
    profile("RHO")
        .properties(&[base_address_among(RHO_ENDPOINTS)])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token Rho issues for your account.",
        )]),
    // The incident-management platform, read with the key its provider issues presented as a
    // bearer token: every request states the media type that provider's API reads and answers its
    // documents in.
    profile("ROOTLY")
        .properties(&[
            published_header(
                "Content-Type",
                "The media type the Rootly API reads and answers this connector's documents in.",
                ROOTLY_MEDIA_TYPE,
            ),
            published_base_address("https://api.rootly.com")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "api_key",
            "The API key Rootly issues for your organization.",
        )]),
    // The customer-data platform, read with the access token its provider issues presented as a
    // bearer token, at the one address it serves that API on.
    profile("RUDDERSTACK")
        .properties(&[published_base_address("https://api.rudderstack.com")
            .published()
            .required()])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token RudderStack issues for your workspace.",
        )]),
    // The application-monitoring platform, read with the token its provider issues presented as a
    // bearer token, at the address of the region the account's data is served in.
    profile("SENTRY")
        .properties(&[base_address_among(SENTRY_ENDPOINTS)])
        .credentials(&[bearer_credential(
            "auth_token",
            "The authentication token Sentry issues for your organization.",
        )]),
    // The fulfilment platform, read with the token its provider issues presented as a bearer
    // token, in the environment of the product the account was created against.
    profile("SHIPBOB")
        .properties(&[base_address_among(SHIPBOB_ENDPOINTS)])
        .credentials(&[bearer_credential(
            "api_token",
            "The API token ShipBob issues for your account.",
        )]),
    // The project-tracking platform: its API takes the token it issues under a header the
    // provider named after itself, which is the key the descriptor is named by as well.
    profile("SHORTCUT")
        .properties(&[published_base_address("https://api.app.shortcut.com/api/v3")
            .published()
            .required()])
        .credentials(&[provider_credential(
            "Shortcut-Token",
            "The API token Shortcut issues for your workspace.",
        )
        .sent_as("Shortcut-Token")]),
    // The session-analytics platform, read with the token its provider issues presented as a
    // bearer token, at the one address that provider serves its API on.
    profile("SMARTLOOK")
        .properties(&[published_base_address("https://api.smartlook.cloud")
            .published()
            .required()])
        .credentials(&[bearer_credential(
            "apiToken",
            "The API token Smartlook issues for your account.",
        )]),
    // The site builder, read with the access token its provider issues presented as a bearer
    // token, at the one address it serves the release this connector reads through on.
    profile("WEBFLOW")
        .properties(&[published_base_address("https://api.webflow.com/v2")
            .published()
            .required()])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token Webflow issues for your site.",
        )]),
    // The customer-messaging platform: its API is called with an account's own user name and
    // password ([`REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS`](super::REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS)),
    // and every request states the TIER the connector reads the account's data through, under a
    // header of the provider's own naming.
    profile("CRISP")
        .properties(&[
            published_header(
                "tier",
                "The tier of the Crisp API this connector reads the account's data through.",
                "plugin",
            )
            .sent_as("X-Crisp-Tier")
            // Recorded: the tier is one the SERVICE supplies and a create may leave unstated,
            // because the connector reads through the tier it publishes when none is stated.
            .optional(),
            published_base_address("https://api.crisp.chat")
                .published()
                .required(),
        ]),
    // The test-automation platform: its API is called with an account's own user name and
    // password ([`REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS`](super::REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS)),
    // and a request addresses the WORKSPACE whose tests it reads in the query the connector
    // writes.
    profile("MABL")
        .properties(&[
            addressed_by(
                "workspace_id",
                "Enter the id of the mabl workspace this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            )
            .sent_as("workspace_id"),
            published_base_address("https://api.mabl.com")
                .published()
                .required(),
        ]),
    // The CRM served on the account's own INSTANCE, called with an account's own user name and
    // password: a request addresses the SPACE whose records it reads through a segment of the
    // address, and the address the connector reaches is written over that instance's host.
    profile("PIPELINER").properties(&[
        addressed_by(
            "SPACE_ID",
            "Enter the id of the Pipeliner space this connection reads.",
            PROPERTY_LOCATION_PATH,
        ),
        addressed_by(
            "INSTANCE_HOST",
            "Enter the host of the Pipeliner instance this connection reaches.",
            PROPERTY_LOCATION_PATH,
        ),
        published_base_address("https://{INSTANCE_HOST}"),
    ]),
    // The automation server served on the account's OWN INSTANCE, called with an account's own
    // user name and password
    // ([`REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS`](super::REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS)):
    // the host that instance answers on is the one thing a create has to name, and the address
    // the connector reaches is written over it.
    profile("JENKINS").properties(&[
        addressed_by(
            "INSTANCE_HOST",
            "Enter the host of the Jenkins instance this connection reaches.",
            PROPERTY_LOCATION_PATH,
        ),
        published_base_address("https://{INSTANCE_HOST}"),
    ]),
    // The customer-support platform served on the account's own BRAND, called with an account's
    // own user name and password: the connector states the media type it accepts, and the address
    // it reaches is written over the subdomain that brand is published under.
    profile("REAMAZE").properties(&[
        published_header(
            "accept",
            "The media type the Re:amaze API answers this connector in.",
            JSON_MEDIA_TYPE,
        ),
        addressed_by(
            "SUBDOMAIN",
            "Enter the subdomain of the Re:amaze brand this connection reads.",
            PROPERTY_LOCATION_PATH,
        )
        .supplied_at_connection_creation(),
        published_base_address("https://{SUBDOMAIN}.reamaze.io/api/v1"),
    ]),
    // The human-resources platform, called with an account's own user name and password: a
    // request addresses the COMPANY whose records it reads through a segment of the address, and
    // the connector states the media type it accepts.
    profile("BAMBOOHR").properties(&[
        accepts_json("The media type the BambooHR API answers this connector in.")
            // Recorded: the media type is one the connector states for itself and a create may
            // leave unstated, as the catalog publishes it for this connector.
            .optional(),
        addressed_by(
            "SUBDOMAIN",
            "Enter the subdomain of the BambooHR company this connection reads.",
            PROPERTY_LOCATION_PATH,
        )
        .supplied_at_connection_creation(),
        published_base_address("https://api.bamboohr.com/api/gateway.php/{SUBDOMAIN}/v1")
            .published()
            .required(),
    ]),
    // The subscription-billing platform served on the account's own SITE, called with an account's
    // own credential: the key that provider issues is the user name of the pair and the password
    // half is one a create may leave unstated, and the address the connector reaches is written
    // over the subdomain that site is published under.
    profile("CHARGEBEE")
        .properties(&[
            addressed_by(
                "SUBDOMAIN",
                "Enter the subdomain of the Chargebee site this connection reads.",
                PROPERTY_LOCATION_PATH,
            )
            .supplied_at_connection_creation(),
            published_base_address("https://{SUBDOMAIN}.chargebee.com/api/v2")
                .published()
                .required(),
        ])
        .basic_credentials(&[PropertySpec::restating(PASSWORD_PROPERTY)
            .credential()
            .optional()]),
    // The customer-support platform served on the account's own subdomain, called with an
    // account's own user name and password.
    profile("GORGIAS").properties(&[
        addressed_by(
            "SUBDOMAIN",
            "Enter the subdomain of the Gorgias account this connection reads.",
            PROPERTY_LOCATION_PATH,
        )
        .supplied_at_connection_creation(),
        published_base_address("https://{SUBDOMAIN}.gorgias.com/api")
            .published()
            .required(),
    ]),
    // The billing platform served on the account's own subdomain, called with an account's own
    // user name and password.
    profile("MAXIO").properties(&[
        addressed_by(
            "SUBDOMAIN",
            "Enter the subdomain of the Maxio site this connection reads.",
            PROPERTY_LOCATION_PATH,
        )
        .supplied_at_connection_creation(),
        published_base_address("https://{SUBDOMAIN}.chargify.com")
            .published()
            .required(),
    ]),
    // The subscription-management platform served at the one address its provider runs its API
    // on, called with an account's own user name and password: that provider versions its API by
    // the media type a request accepts, so the connector states that media type on every request
    // it makes and a create neither writes nor overrides it.
    profile("RECURLY").properties(&[
        published_header(
            ACCEPT_HEADER,
            "The media type the Recurly API answers this connector in, which is the version of \
             that API it reads through.",
            RECURLY_MEDIA_TYPE,
        ),
        published_base_address("https://v3.recurly.com")
            .published()
            .required(),
    ]),
    // The project-management platform served on the account's own subdomain, called with an
    // account's own user name and password.
    profile("TEAMWORK").properties(&[
        addressed_by(
            "SUBDOMAIN",
            "Enter the subdomain of the Teamwork site this connection reads.",
            PROPERTY_LOCATION_PATH,
        )
        .supplied_at_connection_creation(),
        published_base_address("https://{SUBDOMAIN}.teamwork.com")
            .published()
            .required(),
    ]),
    // The test-management platform served on the account's own subdomain, called with an
    // account's own user name and password.
    profile("TESTRAIL").properties(&[
        addressed_by(
            "SUBDOMAIN",
            "Enter the subdomain of the TestRail instance this connection reads.",
            PROPERTY_LOCATION_PATH,
        )
        .supplied_at_connection_creation(),
        published_base_address("https://{SUBDOMAIN}.testrail.io")
            .published()
            .required(),
    ]),
    // The payroll platform, authorized through the provider's own authorization server: its API
    // states the version the connector reads through and the media type it accepts on every
    // request it makes, and is reached at the address of the environment the account lives on.
    profile("GUSTO")
        .properties(&[
            accepts_json("The media type the Gusto API answers this connector in."),
            published_header(
                "ApiVersion",
                "The version of the Gusto API this connector reads through.",
                GUSTO_API_VERSION,
            )
            .sent_as("X-Gusto-API-Version"),
            base_address_among(GUSTO_ENDPOINTS),
        ])
        .authorization_urls(GUSTO_AUTHORIZATION_URLS)
        .token_urls(GUSTO_TOKEN_URLS),
    // The code-quality platform served at the one address its provider runs, reached with the
    // token that provider issues presented as a bearer token: a request addresses the
    // ORGANIZATION whose projects it reads in the query the connector writes.
    profile("SONARCLOUD")
        .properties(&[
            addressed_by(
                "organization",
                "Enter the key of the SonarCloud organization this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            // The provider serves its API at ONE address no account overrides, so the SERVICE
            // supplies it and the caller reads it.
            published_base_address("https://sonarcloud.io")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "token",
            "The token SonarCloud issues for your account.",
        )]),
    // The payments platform: its API is called with the access token of the application the
    // account authorized, presented as a bearer token, and every request states the version of
    // that API the connector reads through.
    profile("SQUARE")
        .properties(&[
            published_header(
                "Square-Version",
                "The version of the Square API this connector reads through.",
                "2026-09-16",
            ),
            base_address_among(SQUARE_ENDPOINTS),
        ])
        .credentials(&[bearer_credential(
            "access_token",
            "The access token Square issues for your application.",
        )]),
    // The analytics platform: its API signs a request in with the session token the provider's
    // own sign-in returns, under a header of its own, and a request addresses the SITE of the
    // account it reads through a segment of the address.
    profile("TABLEAU")
        .properties(&[
            accepts_json("The media type the Tableau API answers this connector in."),
            addressed_by(
                "SITE_ID",
                "Enter the id of the Tableau site this connection reads.",
                PROPERTY_LOCATION_PATH,
            ),
            addressed_by(
                "INSTANCE_HOST",
                "Enter the host of the Tableau instance this connection reaches.",
                PROPERTY_LOCATION_PATH,
            ),
            published_base_address("https://{INSTANCE_HOST}"),
        ])
        .credentials(&[provider_credential(
            "session_token",
            "The credential the Tableau sign-in returns for this connection.",
        )
        .sent_as("X-Tableau-Auth")]),
    // The CRM read at the one address its provider serves its API on, with the token that
    // provider issues presented as a bearer token.
    profile("TWENTY")
        .properties(&[published_base_address("https://api.twenty.com/rest")])
        .credentials(&[bearer_credential(
            "api_token",
            "The API token Twenty issues for your workspace.",
        )]),
    // The form platform, whose API an account reaches in the region its data is served in, with
    // the personal access token the provider issues.
    profile("TYPEFORM")
        .properties(&[base_address_among(TYPEFORM_ENDPOINTS)])
        .credentials(&[bearer_credential(
            "personalAccessToken",
            "The personal access token Typeform issues for your account.",
        )]),
    // The deployment platform: a request addresses the TEAM whose projects it reads, by the
    // team's own identifier or by the slug it is published under, each written into the query of
    // the request the connector makes.
    profile("VERCEL")
        .properties(&[
            addressed_by(
                "teamId",
                "Enter the id of the Vercel team this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            addressed_by(
                "slug",
                "Enter the slug of that Vercel team.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            published_base_address("https://api.vercel.com"),
        ])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token Vercel issues for your account.",
        )]),
    // The experimentation platform: its API takes the token it issues under a header of its own
    // naming, and a request addresses the ACCOUNT it reads through a segment of the address.
    profile("VWO")
        .properties(&[
            addressed_by(
                "accountId",
                "Enter the id of the VWO account this connection reads.",
                PROPERTY_LOCATION_PATH,
            ),
            published_base_address("https://app.vwo.com"),
        ])
        .credentials(&[provider_credential(
            "apiToken",
            "The API token VWO issues for your account.",
        )
        .sent_as("token")]),
    // The accounting platform, authorized through the provider's own authorization server: a
    // request addresses the TENANT of the account it reads under a header of the provider's
    // naming, and states the media type it accepts.
    profile("XERO")
        .properties(&[
            accepts_json("The media type the Xero API answers this connector in."),
            addressed_by(
                "tenantId",
                "Enter the id of the Xero tenant this connection reads.",
                PROPERTY_LOCATION_HEADER,
            )
            .sent_as("Xero-tenant-id"),
            published_base_address("https://api.xero.com"),
        ])
        .authorization_urls(XERO_AUTHORIZATION_URLS)
        .token_urls(XERO_TOKEN_URLS)
        .oauth2(AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER)
        .asking_for(
            "offline_access accounting.settings.read accounting.contacts.read \
             accounting.transactions.read accounting.reports.read",
        ),
    // The three products of the same vendor, each authorized through that vendor's own
    // authorization server and each addressing the ORGANIZATION whose records it reads under the
    // key its own API names — the books and the invoices in the query of the request, the desk
    // in a header of it.
    profile("ZOHOBOOKS")
        .properties(&[
            addressed_by(
                "organization_id",
                "Enter the id of the Zoho Books organization this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            published_base_address("https://www.zohoapis.com/books/v3"),
        ])
        .authorization_urls(ZOHOBOOKS_AUTHORIZATION_URLS)
        .token_urls(ZOHOBOOKS_TOKEN_URLS)
        .oauth2(AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER)
        .asking_for("ZohoBooks.fullaccess.READ"),
    profile("ZOHODESK")
        .properties(&[
            addressed_by(
                "orgId",
                "Enter the id of the Zoho Desk organization this connection reads.",
                PROPERTY_LOCATION_HEADER,
            ),
            published_base_address("https://desk.zoho.com/api/v1"),
        ])
        .authorization_urls(ZOHODESK_AUTHORIZATION_URLS)
        .token_urls(ZOHODESK_TOKEN_URLS)
        .oauth2(AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER)
        .asking_for("Desk.basic.READ,Desk.tickets.READ,Desk.contacts.READ"),
    profile("ZOHOINVOICE")
        .properties(&[
            addressed_by(
                "organization_id",
                "Enter the id of the Zoho Invoice organization this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            published_base_address("https://www.zohoapis.com/invoice/v3"),
        ])
        .authorization_urls(ZOHOINVOICE_AUTHORIZATION_URLS)
        .token_urls(ZOHOINVOICE_TOKEN_URLS)
        .oauth2(AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER)
        .asking_for("ZohoInvoice.fullaccess.READ"),
];

/// The connection types of this module's rows, in the order the rows are written: the types the
/// catalog publishes as read over their provider's own AUTHORIZATION SERVER are the ones whose
/// row records that server's endpoints, so which of these connectors is authorized that way is
/// read off the rows themselves rather than recorded twice.
///
/// EITHER endpoint is enough: a provider that publishes the address its users are sent to for an
/// authorization code runs that server whether or not the catalog records where the code is
/// exchanged, so a row recording one address and not the other is still a row of a connector
/// authorized through the provider.
pub(super) const fn authorized_through_the_providers_server(connection_type: &str) -> bool {
    let mut row = 0;
    while row < PROVIDER_API_CONNECTORS.len() {
        let profile = &PROVIDER_API_CONNECTORS[row];
        if same_name(profile.connection_type, connection_type) {
            return !profile.token_urls.is_empty() || !profile.authorization_code_urls.is_empty();
        }
        row += 1;
    }
    false
}

/// Whether the row of `connection_type` records a credential the PROVIDER ISSUED: a key its own
/// catalog publishes, which is what a connection of such a type is reached with instead of — or
/// beside — an authorization obtained from that provider's own server.
///
/// Read off the rows for the same reason the authorization server is: the credentials a row
/// records are the connector's own published catalog, so which kinds of credential a provider's
/// API takes follows from them rather than being recorded a second time.
pub(super) const fn takes_a_key_the_provider_issued(connection_type: &str) -> bool {
    let mut row = 0;
    while row < PROVIDER_API_CONNECTORS.len() {
        let profile = &PROVIDER_API_CONNECTORS[row];
        if same_name(profile.connection_type, connection_type) {
            return !profile.credentials.is_empty();
        }
        row += 1;
    }
    false
}

/// Whether two names are the same name, as a `const` lookup compares them: the byte-for-byte
/// comparison `==` performs, written out because that operator is not available in a constant.
pub(super) const fn same_name(one: &str, other: &str) -> bool {
    let (one, other) = (one.as_bytes(), other.as_bytes());
    if one.len() != other.len() {
        return false;
    }
    let mut index = 0;
    while index < one.len() {
        if one[index] != other[index] {
            return false;
        }
        index += 1;
    }
    true
}
